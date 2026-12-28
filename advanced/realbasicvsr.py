# Copyright (c) OpenMMLab. All rights reserved.
# Apache-2.0. Inference-only adaptation of MMagic's RealBasicVSRNet and
# BasicVSRNet, without the mmcv/mmengine training framework. Checkpoint keys
# and mathematical operations intentionally match the published architectures.
# https://github.com/open-mmlab/mmagic/tree/main/mmagic/models/editors
import torch
from torch import nn
from torch.nn import functional as F

def warp(x, flow, padding="zeros"):
    n, _, h, w = x.shape
    yy, xx = torch.meshgrid(torch.arange(h, device=x.device, dtype=x.dtype),
                            torch.arange(w, device=x.device, dtype=x.dtype), indexing="ij")
    grid = torch.stack((xx, yy), dim=-1).unsqueeze(0) + flow.permute(0,2,3,1)
    grid = torch.stack((2*grid[...,0]/max(w-1,1)-1, 2*grid[...,1]/max(h-1,1)-1), -1)
    return F.grid_sample(x, grid, mode="bilinear", padding_mode=padding, align_corners=True)

class ResidualBlock(nn.Module):
    def __init__(self, channels=64):
        super().__init__()
        self.conv1=nn.Conv2d(channels,channels,3,1,1)
        self.conv2=nn.Conv2d(channels,channels,3,1,1)
    def forward(self,x):
        return x+self.conv2(F.relu(self.conv1(x),inplace=True))

class ResidualBlocksWithInputConv(nn.Module):
    def __init__(self,in_ch,out_ch=64,blocks=20):
        super().__init__()
        self.main=nn.Sequential(nn.Conv2d(in_ch,out_ch,3,1,1),nn.LeakyReLU(.1,inplace=True),
                                nn.Sequential(*(ResidualBlock(out_ch) for _ in range(blocks))))
    def forward(self,x): return self.main(x)

class ConvModule(nn.Module):
    def __init__(self,cin,cout,act=True):
        super().__init__();self.conv=nn.Conv2d(cin,cout,7,1,3);self.act=act
    def forward(self,x):
        y=self.conv(x)
        return F.relu(y,inplace=True) if self.act else y

class SPyNetBasicModule(nn.Module):
    def __init__(self):
        super().__init__()
        self.basic_module=nn.Sequential(ConvModule(8,32),ConvModule(32,64),ConvModule(64,32),
                                        ConvModule(32,16),ConvModule(16,2,False))
    def forward(self,x):return self.basic_module(x)

class SPyNet(nn.Module):
    def __init__(self):
        super().__init__()
        self.basic_module=nn.ModuleList(SPyNetBasicModule() for _ in range(6))
        self.register_buffer("mean",torch.tensor([.485,.456,.406]).view(1,3,1,1))
        self.register_buffer("std",torch.tensor([.229,.224,.225]).view(1,3,1,1))
    def forward(self,ref,supp):
        h,w=ref.shape[-2:];hh=(h+31)//32*32;ww=(w+31)//32*32
        ref=F.interpolate(ref,(hh,ww),mode="bilinear",align_corners=False)
        supp=F.interpolate(supp,(hh,ww),mode="bilinear",align_corners=False)
        a=[(ref-self.mean)/self.std];b=[(supp-self.mean)/self.std]
        for _ in range(5):
            a.append(F.avg_pool2d(a[-1],2,2,count_include_pad=False))
            b.append(F.avg_pool2d(b[-1],2,2,count_include_pad=False))
        a.reverse();b.reverse()
        flow=ref.new_zeros(ref.shape[0],2,hh//32,ww//32)
        for i,(x,y) in enumerate(zip(a,b)):
            if i:flow=F.interpolate(flow,scale_factor=2,mode="bilinear",align_corners=True)*2
            flow=flow+self.basic_module[i](torch.cat([x,warp(y,flow,"border"),flow],dim=1))
        flow=F.interpolate(flow,(h,w),mode="bilinear",align_corners=False)
        flow[:,0]*=w/ww;flow[:,1]*=h/hh
        return flow

class PixelShufflePack(nn.Module):
    def __init__(self,cin,cout):
        super().__init__();self.upsample_conv=nn.Conv2d(cin,cout*4,3,1,1)
    def forward(self,x):return F.pixel_shuffle(self.upsample_conv(x),2)

class BasicVSRNet(nn.Module):
    def __init__(self):
        super().__init__()
        self.spynet=SPyNet()
        self.backward_resblocks=ResidualBlocksWithInputConv(67)
        self.forward_resblocks=ResidualBlocksWithInputConv(67)
        self.fusion=nn.Conv2d(128,64,1)
        self.upsample1=PixelShufflePack(64,64);self.upsample2=PixelShufflePack(64,64)
        self.conv_hr=nn.Conv2d(64,64,3,1,1);self.conv_last=nn.Conv2d(64,3,3,1,1)
    def forward(self,lrs):
        n,t,c,h,w=lrs.shape
        if t>1:
            a=lrs[:,:-1].reshape(-1,c,h,w);b=lrs[:,1:].reshape(-1,c,h,w)
            backward=self.spynet(a,b).reshape(n,t-1,2,h,w)
            forward=self.spynet(b,a).reshape(n,t-1,2,h,w)
        feat=lrs.new_zeros(n,64,h,w);features=[]
        for i in reversed(range(t)):
            if i<t-1:feat=warp(feat,backward[:,i])
            feat=self.backward_resblocks(torch.cat([lrs[:,i],feat],dim=1));features.append(feat)
        features.reverse();feat=torch.zeros_like(feat);out=[]
        for i in range(t):
            if i:feat=warp(feat,forward[:,i-1])
            cur=lrs[:,i];feat=self.forward_resblocks(torch.cat([cur,feat],dim=1))
            x=F.leaky_relu(self.fusion(torch.cat([features[i],feat],dim=1)),.1)
            x=F.leaky_relu(self.upsample1(x),.1);x=F.leaky_relu(self.upsample2(x),.1)
            x=self.conv_last(F.leaky_relu(self.conv_hr(x),.1))
            x=x+F.interpolate(cur,scale_factor=4,mode="bilinear",align_corners=False)
            out.append(x)
        return torch.stack(out,dim=1)

class RealBasicVSRNet(nn.Module):
    def __init__(self):
        super().__init__()
        self.image_cleaning=nn.Sequential(ResidualBlocksWithInputConv(3),nn.Conv2d(64,3,3,1,1))
        self.basicvsr=BasicVSRNet()
    def forward(self,lqs):
        n,t,c,h,w=lqs.shape
        # Sequential cleaning reduces peak memory. The official inference
        # threshold is 5/255, with at most three cleaning passes.
        for _ in range(3):
            residual=torch.stack([self.image_cleaning(lqs[:,i]) for i in range(t)],dim=1)
            lqs=lqs+residual
            if residual.abs().mean().item()<5/255:break
        return self.basicvsr(lqs)

def load_checkpoint(path, device):
    checkpoint=torch.load(path,map_location="cpu",weights_only=True)
    state=checkpoint.get("state_dict",checkpoint)
    prefix="generator_ema." if any(k.startswith("generator_ema.") for k in state) else "generator."
    state={k[len(prefix):]:v for k,v in state.items() if k.startswith(prefix)}
    if not state:raise RuntimeError("RealBasicVSR checkpoint lacks generator weights")
    model=RealBasicVSRNet()
    model.load_state_dict(state,strict=True)
    return model.eval().to(device)

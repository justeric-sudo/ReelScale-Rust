"""ReelScale advanced inference worker. JSON line protocol; never edits input media."""
import argparse, json, os, sys, traceback
from pathlib import Path
import numpy as np
from PIL import Image

def send(**msg):
    print(json.dumps(msg,ensure_ascii=True),flush=True)

def rgb(path):
    with Image.open(path) as im:return np.array(im.convert("RGB"),dtype=np.uint8)
def uint8(x):return np.clip(np.rint(x*255),0,255).astype(np.uint8)
def padded(a,y,x,tile,pad):
    # Crop and edge-extend a fixed-size tile, keeping source alignment.
    h,w=a.shape[:2];y0=y-pad;x0=x-pad
    y1=y0+tile;x1=x0+tile
    v=a[max(0,y0):min(h,y1),max(0,x0):min(w,x1)]
    return np.pad(v,((max(0,-y0),max(0,y1-h)),(max(0,-x0),max(0,x1-w)),(0,0)),mode="edge")
class BSR:
    def __init__(self,model_path,backend,cache):
        import onnxruntime as ort
        self.ort=ort
        opts=ort.SessionOptions()
        opts.intra_op_num_threads=max(1,min(8,os.cpu_count() or 4))
        opts.inter_op_num_threads=1
        opts.enable_mem_pattern=False
        opts.execution_mode=ort.ExecutionMode.ORT_SEQUENTIAL
        available=ort.get_available_providers()
        choices={"DirectML":"DmlExecutionProvider","TensorRT":"TensorrtExecutionProvider",
                 "CUDA":"CUDAExecutionProvider","CPU":"CPUExecutionProvider"}
        requested=choices.get(backend)
        provider=requested or ("DmlExecutionProvider" if "DmlExecutionProvider" in available else "CPUExecutionProvider")
        if provider not in available:raise RuntimeError(f"{provider} not available; this runtime reports {available}")
        stack=[provider]
        if provider=="TensorrtExecutionProvider":
            Path(cache).mkdir(parents=True,exist_ok=True)
            stack=[(provider,{"trt_engine_cache_enable":True,"trt_engine_cache_path":str(cache)}),"CUDAExecutionProvider","CPUExecutionProvider"]
        elif provider!="CPUExecutionProvider":stack.append("CPUExecutionProvider")
        self.session=ort.InferenceSession(str(model_path),sess_options=opts,providers=stack)
        actual=self.session.get_providers()
        if actual[0]!=provider and backend!="Auto":
            raise RuntimeError(f"Requested {provider}, but loaded {actual}. Install required driver/runtime or select CPU.")
        self.session.disable_fallback()
        self.provider=", ".join(actual)
        info=self.session.get_inputs()[0]
        self.name=info.name;self.tile=int(info.shape[2])
        self.scale=int(self.session.get_outputs()[0].shape[2])//self.tile
        if self.scale not in (2,4) or self.tile not in (256,512):raise RuntimeError("Unexpected BSRGAN ONNX dimensions")
    def frame(self,a):
        h,w=a.shape[:2];s=self.scale;pad=16;core=self.tile-2*pad
        output=np.empty((h*s,w*s,3),dtype=np.uint8)
        for y in range(0,h,core):
            for x in range(0,w,core):
                ch=min(core,h-y);cw=min(core,w-x)
                tile=padded(a,y,x,self.tile,pad)
                inp=np.ascontiguousarray(tile.transpose(2,0,1)[None],dtype=np.float32)/255
                out=self.session.run(None,{self.name:inp})[0]
                if out.shape!=(1,3,self.tile*s,self.tile*s):raise RuntimeError("Unexpected BSRGAN output")
                out=uint8(out[0].transpose(1,2,0))
                output[y*s:(y+ch)*s,x*s:(x+cw)*s]=out[pad*s:(pad+ch)*s,pad*s:(pad+cw)*s]
        return output
    def batch(self,inputs,outputs):
        for source,dest in zip(inputs,outputs):Image.fromarray(self.frame(rgb(source))).save(dest)
class Temporal:
    def __init__(self,model_path,backend,tile):
        import torch
        from realbasicvsr import load_checkpoint
        self.torch=torch
        if backend=="CUDA" and not torch.cuda.is_available():raise RuntimeError("CUDA PyTorch is not available; select CPU")
        self.device="cuda" if backend in ("Auto","CUDA") and torch.cuda.is_available() else "cpu"
        torch.set_num_threads(max(1,min(8,os.cpu_count() or 4)))
        self.model=load_checkpoint(model_path,self.device)
        self.provider="PyTorch "+self.device
        self.tile=max(64,min(256,int(tile) if tile!="0" else 128))
    def batch(self,inputs,outputs):
        t=self.torch
        frames=[rgb(x) for x in inputs]
        h,w=frames[0].shape[:2]
        if any(a.shape!=frames[0].shape for a in frames):raise RuntimeError("Video frame dimensions changed")
        pad=16;core=self.tile
        canvas=[Image.new("RGB",(w*4,h*4)) for _ in frames]
        with t.inference_mode():
            for y in range(0,h,core):
                for x in range(0,w,core):
                    ch=min(core,h-y);cw=min(core,w-x)
                    size=core+2*pad
                    data=np.stack([padded(a,y,x,size,pad) for a in frames])
                    inp=t.from_numpy(data).permute(0,3,1,2).unsqueeze(0).to(self.device,dtype=t.float32)/255
                    out=self.model(inp)[0].clamp(0,1).mul(255).round().to(t.uint8).permute(0,2,3,1).cpu().numpy()
                    for i,im in enumerate(canvas):
                        crop=out[i,pad*4:(pad+ch)*4,pad*4:(pad+cw)*4]
                        im.paste(Image.fromarray(crop),(x*4,y*4))
                    del inp,out
        for im,dest in zip(canvas,outputs):im.save(dest)
def main():
    parser=argparse.ArgumentParser()
    parser.add_argument("--mode",choices=["bsrgan","realbasicvsr"],required=True)
    parser.add_argument("--model",type=Path,required=True)
    parser.add_argument("--backend",default="Auto")
    parser.add_argument("--tile",default="0")
    parser.add_argument("--cache",type=Path,required=True)
    a=parser.parse_args()
    engine=BSR(a.model,a.backend,a.cache) if a.mode=="bsrgan" else Temporal(a.model,a.backend,a.tile)
    send(ready=True,provider=engine.provider)
    for line in sys.stdin:
        try:
            j=json.loads(line)
            if j.get("quit"):return
            inputs=[Path(p) for p in j["inputs"]];outputs=[Path(p) for p in j["outputs"]]
            if not inputs or len(inputs)!=len(outputs) or len(inputs)>16:raise ValueError("Invalid batch")
            engine.batch(inputs,outputs)
            send(ok=True,count=len(outputs))
        except Exception as e:
            traceback.print_exc(file=sys.stderr);send(ok=False,error=str(e));return
if __name__=="__main__":
    try:main()
    except Exception as e:
        traceback.print_exc(file=sys.stderr);send(ready=False,error=str(e));sys.exit(1)

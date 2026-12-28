# Privacy policy

ReelScale processes selected local media on the user's computer. It does not
upload videos, audio, filenames, output, diagnostic results or run logs to
the project, and does not include advertising, analytics or a background service.

## Network and user consent
- Missing tools are offered through a first-start prompt; downloads require
  an affirmative choice. Manual tool installation/update requests also require
  consent. Optional AI models and runtimes require a separate approval.
- Optional weekly external-tool update reminders are off by default for new
  profiles. When enabled they request upstream release metadata, not media.
- Upstream GitHub, download hosts and Python package indexes receive ordinary
  network request information, including IP address and requested resource.
  Third-party components may have their own terms and privacy behavior.
- Compatibility checks, source inspection, comparison and actual encoding
  are local. No application self-update, system startup or registry installation.

## Local data and removal
Settings and logs are stored next to the executable in Data/. Media is written
to the selected output directory. Logs can contain selected local paths and
processing errors. An explicit Windows shutdown option is off by default,
never persisted, and has a 60-second cancellable countdown.
Close ReelScale, then delete its portable directory to remove the app and
local settings/tools. Preserve any desired outputs first, including outputs
saved outside the portable directory. The app does not remove OS-managed logs,
third-party driver installations or unrelated files.

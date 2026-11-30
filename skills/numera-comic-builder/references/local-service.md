# External local service v1

An operator can start a separately managed adapter for their own ComfyUI, SwarmUI or research workflow. Configure the adapter’s expected checkpoint, revision, memory limits, supported reference count and roles before using it. A stock ComfyUI or SwarmUI endpoint needs a matching bridge to interpret this protocol.

The CLI POSTs JSON with `version=1`, `attempt`, `request_sha256`, `project_directory` and the typed `request` to an explicit loopback HTTP URL. The service must bind the same digest and attempt across its own queue. It writes returned image bytes to a new file under the shared project. Redirects and environment proxies are disabled for this path.

An asynchronous acknowledgement contains `request_sha256` and an opaque `handle`. At completion, use the normal accept command. A synchronous response may also include `original` (project-relative path) and `receipt`. The receipt uses evidence `local_service_reported`, attempt, route, ordered reference hashes, actual size, SHA-256 and `original=true`. Send a bounded JSON acknowledgement even for long-running inference. A timeout leaves an unresolved attempt.

Workflow recipes should pin the workflow JSON hash, model license and checkpoint revision. Use DiffSensei's layout/identity conditioning only if the local pipeline implements it. StoryDiffusion workflows need their actual SDXL/SD1.5-compatible sequence and anchor settings. For Story2Board, use a compatible FLUX.1-dev workflow and record the reference-panel assignment. FLUX.2 routes need their own validated graph. Keep weights outside the portable installation.

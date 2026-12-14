# Hermes

Use the root of a trusted Git checkout as the destination. Hermes looks for the nearest ancestor with a `.git` file or directory, including worktrees and submodules. From the portable package, preview the copy and check the path before installing.

```sh
./bin/numera-comic-builder install-skills --source . --client hermes --project "/path/to/repository" --dry-run
./bin/numera-comic-builder install-skills --source . --client hermes --project "/path/to/repository"
```

Open a session in that repository and review the project trust prompt. Check that Hermes lists the five comic skills. The installer copies files into `.hermes/skills/` and leaves trust decisions to you.

Outside Git, point Hermes at the portable package's absolute `skills/` path with [`skills.external_dirs`](https://hermesagent.com/docs/user-guide/features/skills) in your Hermes configuration. Choose one route per project. Keep the portable executable available for the CLI steps.

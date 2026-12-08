# Deploy kurumi.world

Run these commands from the repository root with Podman and SSH available.

```sh
./deploy.sh build
./deploy.sh site
./deploy.sh guestbook
./deploy.sh sh
./deploy.sh all
./deploy.sh status
```

Deployment uses the local `HEAD`. Commit changes locally to publish them. A push to GitHub is optional. The `build` command compiles both Rust services in a Debian 13 container without connecting to either host. Set `CONTAINER_ENGINE=docker` to build with Docker.

The static site and guestbook go to `vps` by default. Override the alias with `DEPLOY_HOST`. The `sh.kurumi.world` service and its assets go to `server` under the SSH user's home directory. Override that alias with `SH_DEPLOY_HOST`. Each component restores its previous files if its health check fails.

Use `./deploy.sh local` to preview the site and guestbook locally. Use `./deploy.sh logs` for the guestbook journal. For sh-server, run `ssh server journalctl --user -u sh.service -n 50`.

# Deploy kurumi.world

Run these commands from the local repository root.

```sh
./deploy.sh build
./deploy.sh site
./deploy.sh guestbook
./deploy.sh sh
./deploy.sh all
./deploy.sh status
```

The script sends the local `HEAD` to the `server` SSH alias. The Rust services build there as `kurumi` with Docker and a Debian 13 build image. Set `BUILD_HOST` to use another SSH build host with Docker access. Commit changes locally to publish them. A push to GitHub is optional. The `build` command compiles both Rust services. The `site` command packages static files.

After the build, the script forwards the packages over SSH using the deploy client's credentials. The static site and guestbook go to `vps` by default. Override the alias with `DEPLOY_HOST`. The `sh.kurumi.world` binary and assets go to `server` under the SSH user's home directory. Override that alias with `SH_DEPLOY_HOST`. Each component restores its previous files if its health check fails.

Use `./deploy.sh local` to preview the site and guestbook locally. Use `./deploy.sh logs` for the guestbook journal. For sh-server, run `ssh server journalctl --user -u sh.service -n 50`.

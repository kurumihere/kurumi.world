# kurumi.world

[My little corner of the internet](https://kurumi.world/).
Feel free to leave a message in the guestbook.

## What's here

- [public](public/) holds the homepage, [tools](https://kurumi.world/tools.html) and guestbook frontend.
- [guestbook](guestbook/) is the Rust service that stores messages and handles moderation.
- [sh](sh/) is a file sharing service with its own [web interface](sh/public/).

## Local preview

With Rust and Node.js installed, run these commands from the repository root.

```sh
cargo build --locked --manifest-path guestbook/Cargo.toml
node tests/preview.js
```

Open [localhost:18737](http://127.0.0.1:18737/). Each preview starts with an empty
guestbook and saves messages in a temporary directory.

## Browser tests

Stop the preview first. Playwright starts its own copy of the site and uses Python 3
to serve the file sharing interface.

```sh
npm ci
npx playwright install chromium
npm test
```

## License

[MIT](LICENSE)

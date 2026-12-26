const { spawn } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'guestbook-'));
const server = spawn('guestbook/target/debug/guestbook', [], {
  stdio: 'inherit',
  env: {
    GB_STATIC: path.resolve('public'),
    GB_ADDR: '127.0.0.1:18737',
    GB_DB: path.join(dir, 'guestbook.json'),
  },
});
process.on('SIGTERM', () => server.kill());
server.on('exit', code => {
  fs.rmSync(dir, { recursive: true, force: true });
  process.exitCode = code || 0;
});

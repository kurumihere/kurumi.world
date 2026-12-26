const { defineConfig } = require('@playwright/test');

module.exports = defineConfig({
  testDir: './tests',
  reporter: [['list'], ['junit', { outputFile: 'test-results/browser.xml' }]],
  use: { browserName: 'chromium', trace: 'retain-on-failure' },
  webServer: [
    {
      command: 'node tests/preview.js',
      url: 'http://127.0.0.1:18737/api/guestbook',
    },
    {
      command: 'python3 -m http.server 18738 --bind 127.0.0.1 --directory sh/public',
      url: 'http://127.0.0.1:18738/',
    },
  ],
});

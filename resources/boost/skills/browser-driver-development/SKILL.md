---
name: browser-driver-development
description: Writes, runs, and debugs Laravel Dusk and Pest browser tests that run on Browser Driver. Use when installing jackbayliss/browser-driver, when working on tests in tests/Browser, when a browser test fails or is flaky, or when setting browser tests up in Docker, Laravel Sail, or GitHub Actions.
license: MIT
metadata:
  author: jackbayliss
---

# Browser Driver

Browser Driver runs Laravel Dusk tests and Pest browser tests in Chrome, in place of ChromeDriver and Playwright. It doesn't add an API: write Dusk tests as Dusk documents them, and Pest tests as Pest does.

## Setting It Up

Google Chrome or Chromium has to be on the machine. Nothing else does, so don't run `php artisan dusk:chrome-driver`, `npm install playwright`, or `npx playwright install`.

With Pest, this is the first line of `tests/Pest.php`:

```php
BrowserDriver\Pest\BrowserDriver::use();
```

With Dusk, `tests/DuskTestCase.php` uses the trait. Its `driver()` method is no longer called, so Chrome flags set there do nothing. Put them in `BROWSER_DRIVER_CHROME_ARGS`.

```php
abstract class DuskTestCase extends BaseTestCase
{
    use \BrowserDriver\Dusk\UsesBrowserDriver;
}
```

## Running Tests

Run `npm run build` first, and again after changing anything in `resources/`, so the browser loads the code being tested.

```bash
# Pest serves the app itself
vendor/bin/pest tests/Browser --filter="signs in"

# Dusk needs the app running at APP_URL
php artisan serve &
php artisan dusk --filter="signs in"
```

`BROWSER_DRIVER_HEADED=1` shows the browser to a person who's watching, and slows it down so that they can follow. Leave it off otherwise.

## When a Test Fails

1. **Read the message.** It names the element and what was wrong with it, such as hidden, disabled, or covered by something else.
2. **Open the screenshot.** Dusk's are in `tests/Browser/screenshots`, with the browser's console log in `tests/Browser/console`. Pest's are in `tests/Browser/Screenshots`.
3. **Read `storage/logs/laravel.log`** if the page shows an error.
4. **If it only fails sometimes,** something on the page happens late. Wait for what shows that it's ready, such as `waitForText('Saved')` in Dusk. Don't add `pause()` or `wait()`, and don't retry.

To find out whether the driver is to blame, run the same test without it. If it only fails on the driver, that's a bug to report at https://github.com/jackbayliss/browser-driver/issues, so don't change the test to work around it:

```bash
BROWSER_DRIVER=webdriver php artisan dusk --filter="signs in"           # ChromeDriver
BROWSER_DRIVER=playwright vendor/bin/pest --filter="signs in"           # Playwright
```

Those need ChromeDriver or Playwright installed, so ask before adding either.

| Error | Fix |
| --- | --- |
| `Could not start Chrome` | Install Chrome or Chromium, or set `BROWSER_DRIVER_CHROME` to its path |
| `Chrome has no screen` | Turn `BROWSER_DRIVER_HEADED` off, or use the Docker image |
| `could not reach the browser` | Start the `browser` service, or correct `BROWSER_DRIVER_URL` |
| `the page crashed` | The container ran out of memory. Give it more, or run fewer tests at once |
| `Could not download` | The first run needs GitHub. Download the file it names, and set `BROWSER_DRIVER_BINARY` to its path |
| `this client needs driverd/…` | Run `vendor/bin/browser-driver install --force` |

## Docker and Sail

Use the image, which has Chrome in it. Never install a browser in the app's own image, or add a Selenium or Playwright container. In `compose.yaml`, set `BROWSER_DRIVER_URL` on the service that runs the tests (`laravel.test` in Sail):

```yaml
services:
  app:
    environment:
      BROWSER_DRIVER_URL: browser:9222

  browser:
    image: ghcr.io/jackbayliss/browser-driver
    ports:
      - '127.0.0.1:6080:6080'
```

Run `docker compose up -d`, then the tests as usual. `localhost` means the app's container to the browser too, so no URL in the app or its tests has to change:

```bash
docker compose exec app vendor/bin/pest tests/Browser
```

When a person wants to watch, ask them to open http://localhost:6080, and add `-e BROWSER_DRIVER_HEADED=1` after `exec`.

## GitHub Actions

GitHub's runners have Chrome. The action only caches the driver, and can pin Chrome's version:

```yaml
name: Browser tests

on: [push, pull_request]

jobs:
  browser:
    runs-on: ubuntu-latest

    steps:
      - uses: actions/checkout@v7

      - uses: shivammathur/setup-php@v2
        with:
          php-version: '8.4'

      - uses: jackbayliss/browser-driver@v0

      - uses: actions/setup-node@v7
        with:
          node-version: 24
          cache: npm

      - run: composer install --no-interaction --prefer-dist

      - run: npm ci

      - run: npm run build

      - run: |
          cp .env.example .env
          php artisan key:generate

      # With Pest:
      - run: vendor/bin/pest tests/Browser

      # With Dusk, instead:
      # - run: |
      #     touch database/database.sqlite
      #     php artisan migrate --force
      #     php artisan serve --port=8000 &
      #     php artisan dusk
      #   env:
      #     APP_URL: http://127.0.0.1:8000

      - uses: actions/upload-artifact@v7
        if: failure()
        with:
          name: browser
          path: |
            tests/Browser/[Ss]creenshots
            tests/Browser/console
          if-no-files-found: ignore
```

## Settings

These are all optional, and can go in `.env`, `phpunit.xml`, or the environment:

| Variable | What it does |
| --- | --- |
| `BROWSER_DRIVER_HEADED` | Shows the browser window |
| `BROWSER_DRIVER_URL` | Where the Docker image is running, such as `browser:9222` |
| `BROWSER_DRIVER_CHROME` | The Chrome or Chromium to run, when it isn't found |
| `BROWSER_DRIVER_CHROME_ARGS` | Extra Chrome flags, separated by spaces |
| `BROWSER_DRIVER_WINDOW` | The window's size, `1920,1080` unless it's set |
| `BROWSER_DRIVER_ANIMATION_SPEED` | Plays CSS animations this many times faster |
| `BROWSER_DRIVER_BINARY` | A `driverd` to use rather than downloading one |

# A new Laravel app in a container, set up as the README says. The driver is built from this checkout.
FROM rust:alpine AS driverd
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
RUN cargo build --release --locked --bin driverd

FROM php:8.4-cli

RUN curl -fsSLo /tmp/chrome.deb "https://dl.google.com/linux/direct/google-chrome-stable_current_$(dpkg --print-architecture).deb" \
    && apt-get update \
    && apt-get install -y /tmp/chrome.deb

RUN apt-get install -y --no-install-recommends git unzip libzip-dev && docker-php-ext-install pcntl sockets zip

COPY --from=composer:2 /usr/bin/composer /usr/bin/composer
COPY --from=driverd /src/target/release/driverd /usr/local/bin/driverd
COPY . /browser-driver

ENV BROWSER_DRIVER_BINARY=/usr/local/bin/driverd COMPOSER_ALLOW_SUPERUSER=1

WORKDIR /app

RUN composer create-project laravel/laravel . --prefer-dist --no-interaction --no-progress \
    && composer config repositories.browser-driver path /browser-driver \
    && composer remove --dev phpunit/phpunit --no-interaction --no-progress \
    && composer require --dev pestphp/pest pestphp/pest-plugin-browser jackbayliss/browser-driver:@dev --with-all-dependencies --no-interaction --no-progress

COPY tests/Docker/Pest.php tests/Pest.php
COPY tests/Docker/WelcomeTest.php tests/Browser/WelcomeTest.php

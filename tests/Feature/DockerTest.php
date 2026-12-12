<?php

it('documents the Docker setup that CI runs', function (string $file, string $from, string $to) {
    $lines = fn (string $contents): string => str_replace("\r\n", "\n", $contents);

    $setup = strstr($lines(file_get_contents(__DIR__."/../Docker/{$file}")), $from);

    expect($setup)->not->toBeFalse();

    expect($lines(file_get_contents(__DIR__.'/../../README.md')))
        ->toContain(rtrim($to === '' ? $setup : strstr($setup, $to, before_needle: true)));
})->with([
    'Chrome' => ['Dockerfile', 'RUN curl', 'RUN apt-get install'],
    'the screen' => ['compose.yaml', '  screen:', ''],
]);

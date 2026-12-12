<?php

it('shows the welcome page', function () {
    visit('/')->assertSee('Laravel')->assertNoJavaScriptErrors();
});

it('uploads a file from the app\'s container', function () {
    file_put_contents($path = sys_get_temp_dir().'/photo.txt', 'From another container');

    visit('/upload')->attach('photo', $path)->assertSee('photo.txt: From another container');
});

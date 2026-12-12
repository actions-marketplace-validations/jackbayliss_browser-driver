<?php

it('shows the welcome page', function () {
    visit('/')->assertSee('Laravel')->assertNoJavaScriptErrors();
});

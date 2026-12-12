<?php

BrowserDriver\Pest\BrowserDriver::use();

pest()->extend(Tests\TestCase::class)->in('Feature', 'Browser');

<?php

use Illuminate\Support\Facades\Route;

Route::view('/', 'welcome');

Route::get('/upload', fn () => <<<'HTML'
    <input type="file" name="photo" onchange="this.files[0].text().then(text => document.querySelector('p').textContent = `${this.files[0].name}: ${text}`)">
    <p></p>
HTML);

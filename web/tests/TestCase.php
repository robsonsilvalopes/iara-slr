<?php

namespace Tests;

use Illuminate\Foundation\Testing\TestCase as BaseTestCase;

abstract class TestCase extends BaseTestCase
{
    public function createApplication()
    {
        $app = parent::createApplication();

        // RefreshDatabase wipes the database (it runs after this): never anything but the test database
        $database = $app['config']->get('database.connections.' . $app['config']->get('database.default') . '.database');
        if (!str_ends_with((string) $database, '_test')) {
            throw new \RuntimeException('Tests must run on a database whose name ends in _test, not "' . $database . '".');
        }

        return $app;
    }
}

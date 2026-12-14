<?php

namespace Tests\Feature;

// use Illuminate\Foundation\Testing\RefreshDatabase;
use Tests\TestCase;

class ExampleTest extends TestCase
{
    /**
     * The home page needs an account: visitors go to the login page.
     */
    public function test_visitors_are_sent_from_the_home_page_to_the_login(): void
    {
        $response = $this->get('/');

        $response->assertRedirect(route('login'));
    }
}

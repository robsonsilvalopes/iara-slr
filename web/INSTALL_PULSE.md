# Installing Laravel Pulse

The `laravel/pulse` package is already in `composer.json`. Follow these steps to finish the installation:

## Step 1: Install the package

```bash
docker compose exec app composer install
# or
docker compose exec app composer update laravel/pulse
```

## Step 2: Publish the migrations and configuration

```bash
# Publish the migrations
docker compose exec app php artisan vendor:publish --tag=pulse-migrations

# Publish the configuration (optional)
docker compose exec app php artisan vendor:publish --tag=pulse-config
```

## Step 3: Run the migrations

```bash
docker compose exec app php artisan migrate
```

## Step 4: Set up the scheduler

The Pulse schedule is already configured in `bootstrap/app.php`. The `pulse:check` command runs every minute while the Laravel scheduler is running.

**Important:** make sure the Laravel scheduler is running. Add this to the server's crontab:

```bash
* * * * * cd /path-to-your-project && php artisan schedule:run >> /dev/null 2>&1
```

If you use Docker, set up a separate container for the scheduler.

## Step 5: Open the dashboard

After the installation, the Pulse dashboard is available at:
- URL: `http://localhost:8000/pulse`
- It requires authentication by default (`auth` middleware)

## Further configuration

Pulse can be configured in `config/pulse.php` (published in Step 2).

For more information, see the [official Laravel Pulse documentation](https://laravel.com/docs/pulse).

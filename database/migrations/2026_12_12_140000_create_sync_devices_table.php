<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

/**
 * Desktop installations connected to an account (ALR-Client-Id), for the list of devices with
 * the option to revoke (sync-api/README.md, section 10).
 */
return new class extends Migration
{
    public function up(): void
    {
        Schema::create('sync_devices', function (Blueprint $table) {
            $table->id();
            $table->foreignId('user_id')->constrained()->cascadeOnDelete();
            $table->char('client_id', 36); // ALR-Client-Id: uuid of the desktop installation
            $table->string('user_agent', 255)->nullable();
            $table->string('ip', 45)->nullable();
            $table->timestamp('last_seen_at')->nullable();
            $table->timestamps();

            $table->unique(['user_id', 'client_id']);
        });

        // The installation each access token was used by: revoking a device revokes its tokens
        Schema::table('oauth_access_tokens', function (Blueprint $table) {
            $table->char('alr_client_id', 36)->nullable()->after('client_id')->index();
        });
    }

    public function down(): void
    {
        Schema::table('oauth_access_tokens', function (Blueprint $table) {
            $table->dropIndex(['alr_client_id']);
            $table->dropColumn('alr_client_id');
        });
        Schema::dropIfExists('sync_devices');
    }
};

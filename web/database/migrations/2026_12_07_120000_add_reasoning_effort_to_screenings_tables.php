<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    /**
     * Run the migrations.
     */
    public function up(): void
    {
        // Reasoning effort sent to OpenRouter (null: the parameter is not sent)
        foreach (['initial_screenings', 'final_screenings'] as $table) {
            Schema::table($table, function (Blueprint $table) {
                $table->string('reasoning_effort', 16)->nullable()->after('temperature');
            });
        }

        // Reasoning tokens of each response (already part of output_tokens and of the cost)
        foreach (['initial_screening_study', 'final_screening_study'] as $table) {
            Schema::table($table, function (Blueprint $table) {
                $table->integer('reasoning_tokens')->nullable()->after('output_tokens');
            });
        }
    }

    /**
     * Reverse the migrations.
     */
    public function down(): void
    {
        foreach (['initial_screenings', 'final_screenings'] as $table) {
            Schema::table($table, function (Blueprint $table) {
                $table->dropColumn('reasoning_effort');
            });
        }

        foreach (['initial_screening_study', 'final_screening_study'] as $table) {
            Schema::table($table, function (Blueprint $table) {
                $table->dropColumn('reasoning_tokens');
            });
        }
    }
};

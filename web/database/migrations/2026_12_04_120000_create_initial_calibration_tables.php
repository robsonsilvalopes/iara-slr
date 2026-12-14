<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

/**
 * Sample calibration of the initial selection: an AI screening configuration is only run over the
 * rest of the studies after it matched the human decisions on a random sample.
 */
return new class extends Migration
{
    public function up(): void
    {
        Schema::table('projects', function (Blueprint $table) {
            $table->boolean('sample_calibration')->default(false)->after('quality_assessment');
            // Thresholds (recall, kappa, minimum included, margin, sample fraction); null = defaults
            $table->json('calibration_settings')->nullable()->after('sample_calibration');
        });

        Schema::create('initial_calibrations', function (Blueprint $table) {
            $table->id();
            $table->foreignId('project_id')->unique()->constrained()->cascadeOnDelete();
            $table->decimal('sample_fraction', 5, 4);
            $table->unsignedBigInteger('seed');
            $table->foreignId('created_by')->nullable()->constrained('users')->nullOnDelete();
            // The configuration released for the rest, who confirmed it and the evaluation at that moment
            $table->unsignedBigInteger('approved_screening_id')->nullable();
            $table->foreignId('approved_by')->nullable()->constrained('users')->nullOnDelete();
            $table->timestamp('approved_at')->nullable();
            $table->json('approval')->nullable();
            // Last consolidation of the AI decisions over the rest
            $table->foreignId('consolidated_by')->nullable()->constrained('users')->nullOnDelete();
            $table->timestamp('consolidated_at')->nullable();
            $table->json('consolidation')->nullable();
            $table->timestamps();
        });

        Schema::create('initial_calibration_study', function (Blueprint $table) {
            $table->id();
            $table->foreignId('initial_calibration_id')->constrained()->cascadeOnDelete();
            $table->foreignId('study_id')->constrained()->cascadeOnDelete();
            // Order of the study in the seeded draw (1 = first drawn)
            $table->unsignedInteger('position');
            $table->timestamps();
            $table->unique(['initial_calibration_id', 'study_id'], 'calibration_study_unique');
        });

        Schema::table('initial_screenings', function (Blueprint $table) {
            // all = every study after duplicates (as before); sample / rest = in or out of the calibration sample
            $table->string('scope', 10)->default('all')->after('temperature');
            $table->foreignId('initial_calibration_id')->nullable()->after('scope')
                ->constrained('initial_calibrations')->nullOnDelete();
        });

        Schema::table('initial_calibrations', function (Blueprint $table) {
            $table->foreign('approved_screening_id')->references('id')->on('initial_screenings')->nullOnDelete();
        });

        Schema::table('studies', function (Blueprint $table) {
            // Who decided the initial selection: human, ai, review (AI flagged it, waiting for a person),
            // reviewed (a person decided a case the AI decided or flagged), na_bulk (included with "include all N/A").
            // Null with a decision = decided before this column existed (by a person).
            $table->string('origem_selecao_inicial', 10)->nullable()->after('comentario_selecao_inicial');
        });
    }

    public function down(): void
    {
        Schema::table('studies', function (Blueprint $table) {
            $table->dropColumn('origem_selecao_inicial');
        });
        Schema::table('initial_calibrations', function (Blueprint $table) {
            $table->dropForeign(['approved_screening_id']);
        });
        Schema::table('initial_screenings', function (Blueprint $table) {
            $table->dropConstrainedForeignId('initial_calibration_id');
            $table->dropColumn('scope');
        });
        Schema::dropIfExists('initial_calibration_study');
        Schema::dropIfExists('initial_calibrations');
        Schema::table('projects', function (Blueprint $table) {
            $table->dropColumn(['sample_calibration', 'calibration_settings']);
        });
    }
};

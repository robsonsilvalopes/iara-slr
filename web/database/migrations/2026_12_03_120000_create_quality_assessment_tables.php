<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

/**
 * Quality assessment phase: an optional step of a project (projects.quality_assessment), with its
 * questions (code, dimension, question), the scores each question can get (score + when to apply
 * it), the assessment runs (human, AI OpenRouter, AI local) and the score each run gave per study.
 */
return new class extends Migration
{
    public function up(): void
    {
        Schema::table('projects', function (Blueprint $table) {
            $table->boolean('quality_assessment')->default(false)->after('type_of_publication');
        });

        DB::statement("ALTER TABLE templates MODIFY COLUMN type ENUM('initial', 'final', 'extraction', 'quality') DEFAULT 'initial'");

        Schema::create('quality_questions', function (Blueprint $table) {
            $table->id();
            $table->foreignId('project_id')->constrained()->cascadeOnDelete();
            $table->string('custom_id', 30)->nullable();
            $table->string('dimension')->nullable();
            $table->text('question');
            $table->timestamps();
        });

        Schema::create('quality_question_options', function (Blueprint $table) {
            $table->id();
            $table->foreignId('quality_question_id')->constrained()->cascadeOnDelete();
            $table->decimal('score', 8, 2);
            $table->text('description')->nullable();
            $table->timestamps();
        });

        Schema::create('quality_assessments', function (Blueprint $table) {
            $table->id();
            $table->foreignId('project_id')->constrained()->cascadeOnDelete();
            $table->string('name');
            $table->string('type', 30);
            $table->foreignId('ai_model_id')->nullable()->constrained('available_models')->nullOnDelete();
            $table->foreignId('template_id')->nullable()->constrained('templates')->nullOnDelete();
            $table->float('temperature')->nullable();
            $table->foreignId('responsible_id')->constrained('users');
            $table->date('date');
            $table->timestamps();
        });

        // One row per AI request: the prompt, the reply and its cost
        Schema::create('quality_assessment_study', function (Blueprint $table) {
            $table->id();
            $table->foreignId('quality_assessment_id')->constrained()->cascadeOnDelete();
            $table->foreignId('study_id')->constrained()->cascadeOnDelete();
            $table->longText('input_ai')->nullable();
            $table->longText('output_ai')->nullable();
            $table->json('evidence')->nullable();
            $table->bigInteger('total_duration')->nullable();
            $table->integer('input_tokens')->nullable();
            $table->integer('output_tokens')->nullable();
            $table->integer('total_tokens')->nullable();
            $table->decimal('cost', 10, 8)->nullable()->default(0);
            $table->timestamps();
            $table->unique(['quality_assessment_id', 'study_id'], 'quality_assessment_study_unique');
        });

        // The score a run gave a study for a question
        Schema::create('study_quality_scores', function (Blueprint $table) {
            $table->id();
            $table->foreignId('quality_assessment_id')->constrained()->cascadeOnDelete();
            $table->foreignId('study_id')->constrained()->cascadeOnDelete();
            $table->foreignId('quality_question_id')->constrained()->cascadeOnDelete();
            $table->decimal('score', 8, 2)->nullable();
            $table->text('justification')->nullable();
            $table->timestamps();
            $table->unique(['quality_assessment_id', 'study_id', 'quality_question_id'], 'study_quality_scores_unique');
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('study_quality_scores');
        Schema::dropIfExists('quality_assessment_study');
        Schema::dropIfExists('quality_assessments');
        Schema::dropIfExists('quality_question_options');
        Schema::dropIfExists('quality_questions');
        DB::statement("DELETE FROM templates WHERE type = 'quality'");
        DB::statement("ALTER TABLE templates MODIFY COLUMN type ENUM('initial', 'final', 'extraction') DEFAULT 'initial'");
        Schema::table('projects', function (Blueprint $table) {
            $table->dropColumn('quality_assessment');
        });
    }
};

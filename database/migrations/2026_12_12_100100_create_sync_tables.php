<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

/**
 * Desktop sync (sync-api/README.md, sections 2, 4 and 10).
 */
return new class extends Migration
{
    public function up(): void
    {
        // Revision counter of each project. null: never synced, so web changes record nothing.
        // purged_rev: tombstones up to this revision were pruned (older cursors get cursorExpired).
        Schema::table('projects', function (Blueprint $table) {
            $table->unsignedBigInteger('sync_rev')->nullable()->after('rev');
            $table->unsignedBigInteger('sync_purged_rev')->default(0)->after('sync_rev');
        });

        // The people of a project (entity `reviewer`). The web used users directly; a reviewer
        // created on a desktop exists before it knows the web account, so user_id is nullable.
        Schema::create('project_reviewers', function (Blueprint $table) {
            $table->id();
            $table->char('uuid', 36)->unique();
            $table->unsignedBigInteger('rev')->default(0);
            $table->foreignId('project_id')->constrained()->cascadeOnDelete();
            $table->foreignId('user_id')->nullable()->constrained()->nullOnDelete();
            $table->string('name');
            $table->string('initials', 20)->nullable();
            $table->timestamps();

            $table->index(['project_id', 'user_id']);
        });

        // One row per synced record, live or deleted: the envelope of the contract (rev,
        // createdAt, updatedAt, updatedBy) and the tombstones. The web keeps deleting the
        // records themselves; their tombstone stays here (deleted_at) for at least 180 days.
        Schema::create('sync_records', function (Blueprint $table) {
            $table->id();
            $table->foreignId('project_id')->constrained()->cascadeOnDelete();
            $table->string('entity', 40);
            $table->char('uuid', 36);
            $table->unsignedBigInteger('record_id')->nullable(); // id in the web table; null once deleted
            $table->unsignedBigInteger('rev');
            $table->timestamp('created_at', 3);
            $table->timestamp('updated_at', 3);
            $table->char('updated_by', 36)->nullable();   // reviewer uuid
            $table->timestamp('deleted_at', 3)->nullable();

            $table->unique(['entity', 'uuid']);
            $table->index(['project_id', 'rev']);
            $table->index(['entity', 'record_id']);
            $table->index(['deleted_at']);
        });

        // Who processes an AI run: `server` (web queue), `client:<installation uuid>` (a desktop)
        // or null (human run). The existing AI runs are processed by the web.
        $runs = [
            'initial_screenings' => 'tipo',
            'final_screenings' => 'tipo',
            'extractions' => 'tipo',
            'quality_assessments' => 'type',
        ];
        foreach ($runs as $name => $kindColumn) {
            Schema::table($name, function (Blueprint $table) {
                $table->string('executor', 64)->nullable()->after('rev');
            });
            DB::table($name)->where($kindColumn, '!=', 'Human')->update(['executor' => 'server']);
        }

        // The PDF travels by its hash (README section 7)
        Schema::table('studies', function (Blueprint $table) {
            $table->char('pdf_sha256', 64)->nullable()->after('pdf_path');
            $table->unsignedBigInteger('pdf_size')->nullable()->after('pdf_sha256');
            $table->index(['project_id', 'pdf_sha256']);
        });

        // Contract fields the web did not record yet
        foreach (['extraction_study', 'quality_assessment_study'] as $name) {
            Schema::table($name, function (Blueprint $table) {
                $table->integer('reasoning_tokens')->nullable()->after('output_tokens');
            });
        }
    }

    public function down(): void
    {
        foreach (['extraction_study', 'quality_assessment_study'] as $name) {
            Schema::table($name, fn (Blueprint $table) => $table->dropColumn('reasoning_tokens'));
        }

        Schema::table('studies', function (Blueprint $table) {
            $table->dropIndex(['project_id', 'pdf_sha256']);
            $table->dropColumn(['pdf_sha256', 'pdf_size']);
        });

        foreach (['initial_screenings', 'final_screenings', 'extractions', 'quality_assessments'] as $name) {
            Schema::table($name, fn (Blueprint $table) => $table->dropColumn('executor'));
        }

        Schema::dropIfExists('sync_records');
        Schema::dropIfExists('project_reviewers');

        Schema::table('projects', fn (Blueprint $table) => $table->dropColumn(['sync_rev', 'sync_purged_rev']));
    }
};

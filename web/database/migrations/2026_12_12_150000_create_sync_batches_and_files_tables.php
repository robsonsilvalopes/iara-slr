<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

/**
 * Desktop sync: push responses by batchId (README section 5.2) and files by SHA-256 with
 * resumable chunked uploads (section 7).
 */
return new class extends Migration
{
    public function up(): void
    {
        // The same batchId returns the stored response; kept at least 7 days
        Schema::create('sync_batches', function (Blueprint $table) {
            $table->char('batch_id', 36)->primary();
            $table->foreignId('project_id')->constrained()->cascadeOnDelete();
            $table->foreignId('user_id')->constrained()->cascadeOnDelete();
            $table->char('request_hash', 64);
            $table->longText('response')->nullable(); // null while the batch is being applied
            $table->timestamp('created_at')->index();
        });

        // A file of a project, stored once by its hash (the same PDF in two studies is one file)
        Schema::create('project_files', function (Blueprint $table) {
            $table->id();
            $table->foreignId('project_id')->constrained()->cascadeOnDelete();
            $table->char('sha256', 64);
            $table->unsignedBigInteger('size');
            $table->string('content_type', 100);
            $table->string('path');
            $table->timestamps();

            $table->unique(['project_id', 'sha256']);
        });

        Schema::create('sync_uploads', function (Blueprint $table) {
            $table->id();
            $table->char('uuid', 36)->unique();
            $table->foreignId('project_id')->constrained()->cascadeOnDelete();
            $table->foreignId('user_id')->constrained()->cascadeOnDelete();
            $table->char('sha256', 64);
            $table->unsignedBigInteger('size');
            $table->string('content_type', 100);
            $table->unsignedBigInteger('received')->default(0);
            $table->string('path'); // the partial file on the local disk
            $table->timestamp('expires_at');
            $table->timestamps();

            $table->index(['project_id', 'sha256']);
        });

        // The pdf_path that studies.pdf_sha256 describes: a PDF the web replaces gets its hash
        // computed again when served
        Schema::table('studies', function (Blueprint $table) {
            $table->string('pdf_hashed_path')->nullable()->after('pdf_size');
        });
    }

    public function down(): void
    {
        Schema::table('studies', function (Blueprint $table) {
            $table->dropColumn('pdf_hashed_path');
        });
        Schema::dropIfExists('sync_uploads');
        Schema::dropIfExists('project_files');
        Schema::dropIfExists('sync_batches');
    }
};

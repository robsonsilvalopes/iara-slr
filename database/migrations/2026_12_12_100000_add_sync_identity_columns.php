<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;
use Illuminate\Support\Str;

/**
 * Desktop sync (sync-api/README.md): every synced record gets a uuid that never changes and
 * the server revision of its last change (rev, 0 until the project is first synced).
 * Users get a uuid too: the contract identifies accounts by uuid, never by the integer id.
 */
return new class extends Migration
{
    /** The web tables of the synced entities (entities.json), plus users. */
    private const TABLES = [
        'users',
        'projects',
        'research_questions',
        'inclusion_criterias',
        'exclusion_criterias',
        'search_strings',
        'templates',
        'quality_questions',
        'quality_question_options',
        'extraction_data',
        'studies',
        'study_inclusion_criteria',
        'study_exclusion_criteria',
        'initial_calibrations',
        'initial_calibration_study',
        'initial_screenings',
        'initial_screening_study',
        'study_inclusion_criteria_screening',
        'study_exclusion_criteria_screening',
        'final_screenings',
        'final_screening_study',
        'extractions',
        'extraction_study',
        'study_extraction_data',
        'quality_assessments',
        'quality_assessment_study',
        'study_quality_scores',
    ];

    public function up(): void
    {
        foreach (self::TABLES as $name) {
            Schema::table($name, function (Blueprint $table) use ($name) {
                // Nullable: rows inserted by the query builder get theirs when they are first synced
                $table->char('uuid', 36)->nullable()->after('id')->unique();
                if ($name !== 'users') {
                    $table->unsignedBigInteger('rev')->default(0)->after('uuid');
                }
            });

            $this->fillUuids($name);
        }
    }

    public function down(): void
    {
        foreach (self::TABLES as $name) {
            Schema::table($name, function (Blueprint $table) use ($name) {
                $table->dropUnique(['uuid']);
                $table->dropColumn($name === 'users' ? ['uuid'] : ['uuid', 'rev']);
            });
        }
    }

    private function fillUuids(string $table): void
    {
        DB::table($table)->whereNull('uuid')->select('id')->orderBy('id')
            ->chunkById(1000, function ($rows) use ($table) {
                $cases = [];
                $bindings = [];
                foreach ($rows as $row) {
                    $cases[] = 'WHEN ? THEN ?';
                    array_push($bindings, $row->id, (string) Str::uuid7());
                }
                $ids = $rows->pluck('id')->all();
                $placeholders = implode(',', array_fill(0, count($ids), '?'));

                DB::update(
                    "UPDATE `$table` SET `uuid` = CASE `id` " . implode(' ', $cases) . " END WHERE `id` IN ($placeholders)",
                    array_merge($bindings, $ids)
                );
            });
    }
};

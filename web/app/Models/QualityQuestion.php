<?php

namespace App\Models;

use App\Sync\Syncable;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\Relations\HasMany;

/**
 * A question of the project's quality assessment (code QA1, QA2..., the dimension it assesses and
 * the question), with the scores it can get, each with a description of when it applies.
 */
class QualityQuestion extends Model
{
    use Syncable;
    protected $fillable = [
        'project_id',
        'custom_id',
        'dimension',
        'question',
    ];

    public function project(): BelongsTo
    {
        return $this->belongsTo(Project::class);
    }

    /** The scores the question can get, highest first. */
    public function options(): HasMany
    {
        return $this->hasMany(QualityQuestionOption::class)->orderByDesc('score')->orderBy('id');
    }

    /** The highest score of the question (0 when it has none). */
    public function maxScore(): float
    {
        return (float) ($this->relationLoaded('options') ? $this->options->max('score') : $this->options()->max('score'));
    }

    /**
     * Next sequential code for a project (QA1, QA2, QA3...).
     */
    public static function generateNextCustomId(int $projectId): string
    {
        $max = self::where('project_id', $projectId)->pluck('custom_id')
            ->map(fn ($id) => preg_match('/^QA(\d+)$/i', (string) $id, $m) ? (int) $m[1] : 0)
            ->max() ?? 0;

        return 'QA' . ($max + 1);
    }
}

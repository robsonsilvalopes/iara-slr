<?php

namespace App\Models;

use App\Sync\HasExecutor;
use App\Sync\Syncable;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Support\Facades\DB;

/**
 * A quality assessment run of a project: by a person (Human) or by an AI model (AI OpenRouter,
 * AI Local), over the studies included in the final selection.
 */
class QualityAssessment extends Model
{
    use Syncable;
    use HasExecutor;

    public const TYPES = ['Human', 'AI OpenRouter', 'AI Local'];

    /** The run kind is in `type` (HasExecutor). */
    public function executorKindColumn(): string
    {
        return 'type';
    }

    protected $fillable = [
        'project_id',
        'name',
        'type',
        'ai_model_id',
        'template_id',
        'temperature',
        'responsible_id',
        'date',
    ];

    protected $casts = [
        'date' => 'date',
        'temperature' => 'float',
    ];

    public function project(): BelongsTo
    {
        return $this->belongsTo(Project::class);
    }

    public function aiModel(): BelongsTo
    {
        return $this->belongsTo(AvailableModel::class, 'ai_model_id');
    }

    public function template(): BelongsTo
    {
        return $this->belongsTo(Template::class, 'template_id');
    }

    public function responsible(): BelongsTo
    {
        return $this->belongsTo(User::class, 'responsible_id');
    }

    public function isAi(): bool
    {
        return $this->type !== 'Human';
    }

    /** Studies the assessment covers: the project's studies included in the final selection. */
    public function eligibleStudies()
    {
        return Study::where('project_id', $this->project_id)->where('status_selecao_final', 1);
    }

    /**
     * Eligible studies the AI has not assessed yet (no reply saved), so that continuing neither
     * pays for the others twice nor overwrites their results.
     */
    public function pendingStudies()
    {
        return $this->eligibleStudies()
            ->whereNotIn('id', DB::table('quality_assessment_study')
                ->where('quality_assessment_id', $this->id)
                ->whereNotNull('output_ai')
                ->select('study_id'));
    }

    /**
     * Ids of the eligible studies already assessed: for AI runs, those with a reply saved; for
     * human runs, those with at least one score saved.
     *
     * @return int[]
     */
    public function assessedStudyIds(): array
    {
        $eligible = $this->eligibleStudies()->select('id');
        $query = $this->isAi()
            ? DB::table('quality_assessment_study')->whereNotNull('output_ai')
            : DB::table('study_quality_scores');

        return $query->where('quality_assessment_id', $this->id)
            ->whereIn('study_id', $eligible)
            ->distinct()
            ->pluck('study_id')
            ->map(fn ($id) => (int) $id)
            ->all();
    }
}

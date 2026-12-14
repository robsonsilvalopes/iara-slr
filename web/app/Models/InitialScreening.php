<?php

namespace App\Models;

use App\Sync\HasExecutor;
use App\Sync\Syncable;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class InitialScreening extends Model
{
    use Syncable;
    use HasExecutor;
    use HasFactory;

    protected $fillable = [
        'project_id',
        'nome',
        'tipo',
        'ai_model_id',
        'template_id',
        'temperature',
        'reasoning_effort',
        'scope',
        'initial_calibration_id',
        'responsavel_id',
        'data',
    ];

    protected $casts = [
        'data' => 'date',
        'temperature' => 'float',
    ];

    /**
     * Get the project that owns the initial screening.
     */
    public function project()
    {
        return $this->belongsTo(Project::class);
    }

    /**
     * Get the AI model used for the screening (if applicable).
     */
    public function aiModel()
    {
        return $this->belongsTo(AvailableModel::class, 'ai_model_id');
    }

    /**
     * Get the template used for the screening (if applicable).
     */
    public function template()
    {
        return $this->belongsTo(Template::class, 'template_id');
    }

    /**
     * Get the user responsible for the screening.
     */
    public function responsavel()
    {
        return $this->belongsTo(User::class, 'responsavel_id');
    }

    /**
     * The sample calibration this screening belongs to (scope sample or rest).
     */
    public function calibration()
    {
        return $this->belongsTo(InitialCalibration::class, 'initial_calibration_id');
    }

    /**
     * The studies this screening covers: every study kept after the duplicates phase (scope all),
     * or only those in (sample) or out of (rest) the sample of its calibration.
     */
    public function scopedStudies(): \Illuminate\Database\Eloquent\Builder
    {
        $query = Study::where('project_id', $this->project_id)->where('status_duplicados_exclusao', 1);
        self::applyScope($query, $this->scope, $this->initial_calibration_id);

        return $query;
    }

    /**
     * Limit a study query (on the studies table) to a screening scope.
     */
    public static function applyScope($query, ?string $scope, ?int $calibrationId): void
    {
        if (!in_array($scope, ['sample', 'rest'], true)) {
            return;
        }
        $inSample = fn ($q) => $q->select('study_id')->from('initial_calibration_study')
            ->where('initial_calibration_id', $calibrationId ?? 0);
        if ($scope === 'sample') {
            $query->whereIn('studies.id', $inSample);
        } else {
            $query->whereNotIn('studies.id', $inSample);
        }
    }

    /**
     * Get the studies for this screening.
     */
    public function studies()
    {
        return $this->belongsToMany(Study::class, 'initial_screening_study')
            ->withPivot('status', 'input_ai', 'output_ai')
            ->withTimestamps();
    }
}

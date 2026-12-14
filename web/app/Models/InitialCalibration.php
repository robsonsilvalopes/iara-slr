<?php

namespace App\Models;

use App\Sync\Syncable;
use Illuminate\Database\Eloquent\Model;

/**
 * Sample calibration of a project's initial selection (one per project): the random sample of
 * studies, the screening configuration approved on it and the last consolidation over the rest.
 */
class InitialCalibration extends Model
{
    use Syncable;
    protected $fillable = [
        'project_id',
        'sample_fraction',
        'seed',
        'created_by',
        'approved_screening_id',
        'approved_by',
        'approved_at',
        'approval',
        'consolidated_by',
        'consolidated_at',
        'consolidation',
    ];

    protected $casts = [
        'sample_fraction' => 'float',
        'seed' => 'integer',
        'approved_at' => 'datetime',
        'approval' => 'array',
        'consolidated_at' => 'datetime',
        'consolidation' => 'array',
    ];

    public function project()
    {
        return $this->belongsTo(Project::class);
    }

    /** Studies of the sample, in the order they were drawn. */
    public function studies()
    {
        return $this->belongsToMany(Study::class, 'initial_calibration_study')
            ->withPivot('position')
            ->withTimestamps()
            ->orderBy('initial_calibration_study.position');
    }

    /** Screenings limited to the sample or to the rest of this calibration. */
    public function screenings()
    {
        return $this->hasMany(InitialScreening::class);
    }

    public function approvedScreening()
    {
        return $this->belongsTo(InitialScreening::class, 'approved_screening_id');
    }

    public function creator()
    {
        return $this->belongsTo(User::class, 'created_by');
    }

    public function approver()
    {
        return $this->belongsTo(User::class, 'approved_by');
    }

    public function consolidator()
    {
        return $this->belongsTo(User::class, 'consolidated_by');
    }
}

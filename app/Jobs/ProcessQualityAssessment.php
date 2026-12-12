<?php

namespace App\Jobs;

use App\Models\QualityAssessment;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Support\Facades\Log;

/**
 * Starts an AI quality assessment: one ProcessQualityAssessmentStudy per study included in the
 * final selection (or only the studies without a reply yet).
 */
class ProcessQualityAssessment implements ShouldQueue
{
    use Queueable;

    public function __construct(public QualityAssessment $assessment, public bool $pendingOnly = false)
    {
    }

    public function handle(): void
    {
        // A run processed by a desktop (executor client:…) is never processed by the web queue
        if ($this->assessment->processedByClient()) {
            Log::info('ProcessQualityAssessment: skipped, the run is processed by a desktop', ['run_id' => $this->assessment->id]);
            return;
        }

        $assessment = $this->assessment->load(['project', 'template', 'aiModel', 'responsible']);
        if ($problem = ProcessQualityAssessmentStudy::problem($assessment)) {
            Log::error('ProcessQualityAssessment: ' . $problem, ['quality_assessment_id' => $assessment->id]);
            return;
        }

        $studies = ($this->pendingOnly ? $assessment->pendingStudies() : $assessment->eligibleStudies())
            ->orderBy('custom_id')
            ->get();

        foreach ($studies as $study) {
            ProcessQualityAssessmentStudy::dispatch($assessment, $study);
        }

        Log::info('ProcessQualityAssessment: dispatched jobs per study', [
            'quality_assessment_id' => $assessment->id,
            'studies_count' => $studies->count(),
            'pending_only' => $this->pendingOnly,
        ]);
    }
}

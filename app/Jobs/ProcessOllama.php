<?php

namespace App\Jobs;

use App\Models\InitialScreening;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;

class ProcessOllama implements ShouldQueue
{
    use Queueable;

    protected $initialScreening;

    /** When true, only studies without a result (status NULL) are (re)processed. */
    protected bool $onlyPending;

    /**
     * Create a new job instance.
     */
    public function __construct(InitialScreening $initialScreening, bool $onlyPending = false)
    {
        $this->initialScreening = $initialScreening;
        $this->onlyPending = $onlyPending;
    }

    /**
     * Execute the job: validate screening and dispatch one ProcessOllamaStudy per study.
     */
    public function handle(): void
    {
        // A run processed by a desktop (executor client:…) is never processed by the web queue
        if ($this->initialScreening->processedByClient()) {
            Log::info('ProcessOllama: skipped, the run is processed by a desktop', ['run_id' => $this->initialScreening->id]);
            return;
        }

        $this->initialScreening->load(['project', 'template', 'aiModel', 'responsavel']);

        if ($this->initialScreening->tipo !== 'AI Local') {
            Log::warning('ProcessOllama called for non-AI Local screening', [
                'screening_id' => $this->initialScreening->id,
                'tipo' => $this->initialScreening->tipo
            ]);
            return;
        }

        if (!$this->initialScreening->template) {
            Log::error('ProcessOllama: Template not found', [
                'screening_id' => $this->initialScreening->id
            ]);
            return;
        }

        if (!$this->initialScreening->aiModel) {
            Log::error('ProcessOllama: AI Model not found', [
                'screening_id' => $this->initialScreening->id
            ]);
            return;
        }

        $user = $this->initialScreening->responsavel;
        if (!$user || !$user->ollama_url) {
            Log::error('ProcessOllama: Ollama URL not found', [
                'screening_id' => $this->initialScreening->id,
                'user_id' => $user?->id
            ]);
            return;
        }

        // Only the studies the screening covers (all, or the calibration sample or rest)
        $studies = $this->initialScreening->scopedStudies()
            ->when($this->onlyPending, function ($query) {
                // Skip studies that already have an include/exclude decision in this screening
                $query->whereNotIn('id', DB::table('initial_screening_study')
                    ->where('initial_screening_id', $this->initialScreening->id)
                    ->whereNotNull('status')
                    ->select('study_id'));
            })
            ->orderBy('custom_id')
            ->get();

        foreach ($studies as $study) {
            ProcessOllamaStudy::dispatch($this->initialScreening, $study);
        }

        Log::info('ProcessOllama: Dispatched jobs per study', [
            'screening_id' => $this->initialScreening->id,
            'studies_count' => $studies->count(),
            'only_pending' => $this->onlyPending,
        ]);
    }
}

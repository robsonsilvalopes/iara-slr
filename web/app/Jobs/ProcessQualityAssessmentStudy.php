<?php

namespace App\Jobs;

use App\Sync\SyncWrites;
use App\Models\QualityAssessment;
use App\Models\Study;
use App\Services\QualityAssessmentAi;
use App\Services\StudyMarkdown;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;

/**
 * AI quality assessment of one study (OpenRouter or Ollama): sends the full text with the
 * questions, saves the request and reply, and the score, justification and passages per question.
 */
class ProcessQualityAssessmentStudy implements ShouldQueue
{
    use Queueable;

    public function __construct(public QualityAssessment $assessment, public Study $study)
    {
    }

    /** Why the assessment cannot run, or null when it can. */
    public static function problem(QualityAssessment $assessment): ?string
    {
        if (!$assessment->isAi()) {
            return 'not an AI assessment';
        }
        if (!$assessment->template) {
            return 'template not found';
        }
        if (!$assessment->aiModel) {
            return 'AI model not found';
        }
        $user = $assessment->responsible;
        if ($assessment->type === 'AI OpenRouter' && !$user?->openrouter_api_key) {
            return 'OpenRouter API key not found';
        }
        if ($assessment->type === 'AI Local' && !$user?->ollama_url) {
            return 'Ollama URL not found';
        }

        return null;
    }

    public function handle(QualityAssessmentAi $ai): void
    {
        // A run processed by a desktop (executor client:…) is never processed by the web queue
        if ($this->assessment->processedByClient()) {
            Log::info('ProcessQualityAssessmentStudy: skipped, the run is processed by a desktop', ['run_id' => $this->assessment->id]);
            return;
        }

        $assessment = $this->assessment->load(['project', 'template', 'aiModel', 'responsible']);
        $study = $this->study;
        if ($problem = self::problem($assessment)) {
            Log::error('ProcessQualityAssessmentStudy: ' . $problem, ['quality_assessment_id' => $assessment->id]);
            return;
        }

        $questions = $assessment->project->qualityQuestions()->with('options')->orderBy('id')->get()
            ->sortBy(fn ($q) => $ai->keyFor($q), SORT_NATURAL)->values();
        $keys = ['quality_assessment_id' => $assessment->id, 'study_id' => $study->id];
        $prompt = null;

        try {
            // Full text: the Markdown generated from the PDF on upload
            $fullText = app(StudyMarkdown::class)->fullTextFor($study);
            if (!$fullText['has_text']) {
                SyncWrites::updateOrInsert('quality_assessment_study', $keys, [
                    'input_ai' => null, 'output_ai' => null, 'evidence' => null, 'total_duration' => null,
                    'input_tokens' => null, 'output_tokens' => null, 'total_tokens' => null, 'cost' => 0,
                    'updated_at' => now(), 'created_at' => DB::raw('COALESCE(created_at, NOW())'),
                ]);
                return;
            }

            $prompt = $ai->prompt($assessment, $study, $fullText['content'], $questions);
            $reply = $ai->send($assessment, $prompt);
            $output = $ai->parseJson($reply['content']);
            $evidence = $ai->evidenceFromOutput($output, $questions);

            SyncWrites::updateOrInsert('quality_assessment_study', $keys, [
                'input_ai' => $prompt,
                'output_ai' => $reply['body'],
                'evidence' => $evidence ? json_encode($evidence, JSON_UNESCAPED_UNICODE) : null,
                'total_duration' => $reply['duration'],
                'input_tokens' => $reply['input_tokens'],
                'output_tokens' => $reply['output_tokens'],
                'total_tokens' => $reply['total_tokens'],
                'cost' => $reply['cost'],
                'updated_at' => now(),
                'created_at' => DB::raw('COALESCE(created_at, NOW())'),
            ]);

            foreach ($ai->scoresFromOutput($output, $questions) as $questionId => $answer) {
                SyncWrites::updateOrInsert('study_quality_scores', $keys + ['quality_question_id' => $questionId],
                    $answer + ['updated_at' => now(), 'created_at' => DB::raw('COALESCE(created_at, NOW())')]);
            }
        } catch (\Exception $e) {
            Log::error('ProcessQualityAssessmentStudy: error processing study', [
                'quality_assessment_id' => $assessment->id,
                'study_id' => $study->id,
                'error' => $e->getMessage(),
            ]);
            SyncWrites::updateOrInsert('quality_assessment_study', $keys, [
                'input_ai' => $prompt,
                'output_ai' => json_encode(['error' => $e->getMessage()]),
                'updated_at' => now(),
                'created_at' => DB::raw('COALESCE(created_at, NOW())'),
            ]);
        }
    }
}

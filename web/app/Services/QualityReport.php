<?php

namespace App\Services;

use App\Http\Controllers\QualityQuestionController;
use App\Models\Project;
use App\Models\QualityAssessment;
use Illuminate\Support\Facades\DB;

/**
 * The quality assessment of a project for the report and the PRISMA checklist: the questions with
 * their scores, the assessment runs and, per run, the score of each study included in the final
 * selection. Empty when the project does not use the quality assessment phase.
 */
class QualityReport
{
    /**
     * @return array{enabled: bool, questions: array, max_total: float, assessments: array}
     */
    public function for(Project $project): array
    {
        if (!$project->quality_assessment) {
            return ['enabled' => false, 'questions' => [], 'max_total' => 0.0, 'assessments' => []];
        }

        $questions = QualityQuestionController::listFor($project);
        $studies = $project->studies()->where('status_selecao_final', 1)->get(['id', 'custom_id', 'name'])
            ->sortBy('custom_id', SORT_NATURAL)->values();

        $assessments = $project->qualityAssessments()->with(['aiModel', 'template', 'responsible'])->orderBy('date')->orderBy('id')->get()
            ->map(function (QualityAssessment $assessment) use ($studies, $questions) {
                $scores = DB::table('study_quality_scores')->where('quality_assessment_id', $assessment->id)->get()
                    ->groupBy('study_id')->map(fn ($rows) => $rows->keyBy('quality_question_id'));

                $rows = $studies->map(function ($study) use ($scores, $questions) {
                    $studyScores = $scores[$study->id] ?? collect();
                    $byQuestion = [];
                    foreach ($questions as $q) {
                        $value = $studyScores[$q['id']]->score ?? null;
                        $byQuestion[$q['id']] = $value !== null ? (float) $value : null;
                    }

                    return [
                        'custom_id' => $study->custom_id,
                        'name' => $study->name,
                        'scores' => $byQuestion,
                        'assessed' => $studyScores->isNotEmpty(),
                        'total' => array_sum(array_filter($byQuestion, fn ($v) => $v !== null)),
                    ];
                })->all();

                return [
                    'name' => $assessment->name,
                    'type' => $assessment->type,
                    'model' => $assessment->aiModel?->name,
                    'template' => $assessment->template?->name,
                    'temperature' => $assessment->temperature,
                    'responsible' => $assessment->responsible?->name,
                    'date' => $assessment->date?->format('Y-m-d'),
                    'who' => $this->who($assessment),
                    'studies' => $rows,
                    'assessed' => count(array_filter($rows, fn ($r) => $r['assessed'])),
                ];
            })->all();

        return [
            'enabled' => true,
            'questions' => $questions,
            'max_total' => (float) array_sum(array_column($questions, 'max_score')),
            'assessments' => $assessments,
        ];
    }

    /** Who assessed: the person, or the model, provider and prompt template. */
    public function who(QualityAssessment $assessment): string
    {
        if (!$assessment->isAi()) {
            return 'human reviewer' . ($assessment->responsible ? ' (' . $assessment->responsible->name . ')' : '');
        }

        return 'automation: large language model ' . ($assessment->aiModel?->name ?: 'not recorded')
            . ($assessment->type === 'AI Local' ? ' run locally (Ollama)' : ' via OpenRouter')
            . ($assessment->template ? ', prompt template "' . $assessment->template->name . '"' : '')
            . ($assessment->temperature !== null ? ', temperature ' . $assessment->temperature : '');
    }

    /** A score without trailing zeros (1, 0.5, 2.25). */
    public static function format(?float $score): string
    {
        return $score === null ? '-' : rtrim(rtrim(number_format($score, 2, '.', ''), '0'), '.');
    }
}

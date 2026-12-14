<?php

namespace App\Http\Controllers;

use App\Jobs\ProcessQualityAssessment;
use App\Models\AvailableModel;
use App\Models\Project;
use App\Models\QualityAssessment;
use App\Models\Study;
use App\Models\Template;
use App\Services\QualityAssessmentAi;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;

/**
 * Quality assessment phase of a project (only when the project enables it): the phase page with
 * the questions and the assessment runs, each run's page with the score per study and question,
 * AI processing, and the Excel download. Owner and collaborators use it, as data extraction.
 */
class QualityAssessmentController extends Controller
{
    private function authorizeProject(Project $project): void
    {
        QualityQuestionController::authorizeProject($project);
    }

    private function authorizeAssessment(Project $project, QualityAssessment $assessment): void
    {
        $this->authorizeProject($project);
        abort_unless($assessment->project_id === $project->id, 404);
    }

    /** The phase page: questions and assessment runs. */
    public function page(Project $project)
    {
        $this->authorizeProject($project);

        return view('content.projects.quality', compact('project'));
    }

    /** The assessment runs of the project, with their progress. */
    public function index(Project $project)
    {
        $this->authorizeProject($project);

        $total = $project->studies()->where('status_selecao_final', 1)->count();
        $queued = $this->queuedJobsByAssessment();

        $data = $project->qualityAssessments()->with(['aiModel', 'template', 'responsible'])->latest()->get()
            ->map(function (QualityAssessment $assessment) use ($total, $queued, $project) {
                $done = count($assessment->assessedStudyIds());
                $pending = $queued[$assessment->id] ?? 0;

                return [
                    'id' => $assessment->id,
                    'name' => $assessment->name,
                    'type' => $assessment->type,
                    'ai_model' => $assessment->aiModel?->name,
                    'template' => $assessment->template?->name,
                    'temperature' => $assessment->temperature,
                    'responsible' => $assessment->responsible?->name,
                    'date' => $assessment->date?->format('Y-m-d'),
                    'assessed' => $done,
                    'total' => $total,
                    'progress' => $total > 0 ? round($done / $total * 100, 1) : 0,
                    'status' => $pending > 0 ? 'processing' : ($total > 0 && $done >= $total ? 'completed' : 'incomplete'),
                    'url' => route('quality-assessments.show', [$project, $assessment]),
                ];
            });

        return response()->json(['success' => true, 'data' => $data]);
    }

    /** Options of the new assessment form: AI models of a type, quality templates, people. */
    public function options(Request $request, Project $project)
    {
        $this->authorizeProject($project);

        $type = $request->get('type');
        $models = in_array($type, ['AI OpenRouter', 'AI Local'], true)
            ? AvailableModel::where('user_id', Auth::id())
                ->where('type', $type === 'AI OpenRouter' ? 'openrouter' : 'local')
                ->orderBy('name')->get(['id', 'name'])
            : [];

        $users = collect([$project->user])->merge($project->collaborators()->get())
            ->filter()->unique('id')
            ->map(fn ($u) => ['id' => $u->id, 'name' => $u->name, 'email' => $u->email])->values();

        return response()->json([
            'success' => true,
            'models' => $models,
            'templates' => $project->templates()->where('type', 'quality')->orderBy('name')->get(['id', 'name']),
            'users' => $users,
        ]);
    }

    public function store(Request $request, Project $project)
    {
        $this->authorizeProject($project);

        $validated = $request->validate([
            'name' => 'required|string|max:255',
            'type' => 'required|in:' . implode(',', QualityAssessment::TYPES),
            'ai_model_id' => 'nullable|integer',
            'template_id' => 'nullable|integer',
            'temperature' => 'nullable|numeric|min:0|max:2',
            'responsible_id' => 'required|integer',
            'date' => 'required|date',
        ]);

        $isAi = $validated['type'] !== 'Human';
        $users = collect([$project->user_id])->merge($project->collaborators()->pluck('users.id'));
        if (!$users->contains((int) $validated['responsible_id'])) {
            return $this->invalid('The responsible person must be the owner or a collaborator of the project.');
        }
        if (!$project->qualityQuestions()->exists()) {
            return $this->invalid('Add the quality assessment questions before creating an assessment.');
        }
        if ($isAi) {
            $model = AvailableModel::find($validated['ai_model_id'] ?? 0);
            $expected = $validated['type'] === 'AI OpenRouter' ? 'openrouter' : 'local';
            if (!$model || $model->user_id !== Auth::id() || $model->type !== $expected) {
                return $this->invalid('Choose one of your AI models of this type.');
            }
            $template = Template::find($validated['template_id'] ?? 0);
            if (!$template || $template->project_id !== $project->id || $template->type !== 'quality') {
                return $this->invalid('Choose a quality assessment template of this project.');
            }
        }

        $assessment = $project->qualityAssessments()->create([
            'name' => $validated['name'],
            'type' => $validated['type'],
            'ai_model_id' => $isAi ? $validated['ai_model_id'] : null,
            'template_id' => $isAi ? $validated['template_id'] : null,
            'temperature' => $isAi ? ($validated['temperature'] ?? 0.1) : null,
            'responsible_id' => $validated['responsible_id'],
            'date' => $validated['date'],
        ]);

        if ($isAi) {
            ProcessQualityAssessment::dispatch($assessment);
        }

        return response()->json([
            'success' => true,
            'message' => $isAi ? 'Assessment created. Processing started in the background.' : 'Assessment created.',
            'redirect_url' => $isAi ? null : route('quality-assessments.show', [$project, $assessment]),
        ]);
    }

    /** An assessment's page: the score per study and question. */
    public function show(Project $project, QualityAssessment $qualityAssessment)
    {
        $this->authorizeAssessment($project, $qualityAssessment);
        $assessment = $qualityAssessment->load(['aiModel', 'template', 'responsible']);

        $questions = QualityQuestionController::listFor($project);
        $maxTotal = array_sum(array_column($questions, 'max_score'));

        $scores = DB::table('study_quality_scores')->where('quality_assessment_id', $assessment->id)->get()
            ->groupBy('study_id');
        $runs = DB::table('quality_assessment_study')->where('quality_assessment_id', $assessment->id)->get()
            ->keyBy('study_id');
        $assessed = array_flip($assessment->assessedStudyIds());

        $studies = $assessment->eligibleStudies()->orderBy('custom_id')->get()
            ->sortBy('custom_id', SORT_NATURAL)->values()
            ->map(function (Study $study) use ($scores, $runs, $assessed) {
                $studyScores = ($scores[$study->id] ?? collect())->mapWithKeys(fn ($row) => [
                    (int) $row->quality_question_id => [
                        'score' => $row->score !== null ? (float) $row->score : null,
                        'justification' => $row->justification,
                    ],
                ]);
                $run = $runs[$study->id] ?? null;

                return [
                    'id' => $study->id,
                    'custom_id' => $study->custom_id,
                    'name' => $study->name,
                    'doi' => $study->doi,
                    'pdf_path' => $study->pdf_path,
                    'md_path' => $study->md_path,
                    'assessed' => isset($assessed[$study->id]),
                    'scores' => $studyScores,
                    'total' => $studyScores->sum(fn ($s) => $s['score'] ?? 0),
                    'input_ai' => $run->input_ai ?? null,
                    'output_ai' => $run->output_ai ?? null,
                    'evidence' => !empty($run?->evidence) ? json_decode($run->evidence, true) : null,
                ];
            });

        $assessedCount = $studies->where('assessed', true)->count();
        $statusItems = [
            ['label' => 'Assessed', 'count' => $assessedCount, 'color' => 'success', 'icon' => 'ri-checkbox-circle-line'],
            ['label' => 'Not assessed', 'count' => $studies->count() - $assessedCount, 'color' => 'secondary', 'icon' => 'ri-checkbox-blank-circle-line'],
        ];

        return view('content.projects.quality_assessment', compact('project', 'assessment', 'questions', 'studies', 'maxTotal', 'statusItems'));
    }

    /** Save a person's scores (and justifications) of a study. */
    public function saveScores(Request $request, Project $project, QualityAssessment $qualityAssessment, Study $study)
    {
        $this->authorizeAssessment($project, $qualityAssessment);
        abort_unless($study->project_id === $project->id, 404);

        $validated = $request->validate([
            'scores' => 'required|array',
            'scores.*.question_id' => 'required|integer',
            'scores.*.score' => 'nullable|numeric',
            'scores.*.justification' => 'nullable|string|max:10000',
        ]);

        $questions = $project->qualityQuestions()->with('options')->get()->keyBy('id');
        $keys = ['quality_assessment_id' => $qualityAssessment->id, 'study_id' => $study->id];

        DB::transaction(function () use ($validated, $questions, $keys) {
            foreach ($validated['scores'] as $row) {
                $question = $questions[(int) $row['question_id']] ?? null;
                if (!$question) {
                    continue;
                }
                $score = $row['score'] ?? null;
                if ($score !== null && !$question->options->contains(fn ($o) => abs((float) $o->score - (float) $score) < 0.0001)) {
                    abort(422, "The score {$score} is not one of the scores of {$question->custom_id}.");
                }
                $justification = trim((string) ($row['justification'] ?? ''));
                if ($score === null && $justification === '') {
                    DB::table('study_quality_scores')->where($keys + ['quality_question_id' => $question->id])->delete();
                    continue;
                }
                DB::table('study_quality_scores')->updateOrInsert(
                    $keys + ['quality_question_id' => $question->id],
                    [
                        'score' => $score,
                        'justification' => $justification !== '' ? $justification : null,
                        'updated_at' => now(),
                        'created_at' => DB::raw('COALESCE(created_at, NOW())'),
                    ]
                );
            }
        });

        $total = DB::table('study_quality_scores')->where($keys)->sum('score');

        return response()->json(['success' => true, 'message' => 'Scores saved.', 'total' => (float) $total]);
    }

    /** Run the AI again: on every study, or only on those without a reply. */
    public function process(Request $request, Project $project, QualityAssessment $qualityAssessment)
    {
        $this->authorizeAssessment($project, $qualityAssessment);
        if (!$qualityAssessment->isAi()) {
            return $this->invalid('This assessment is not processed by AI.');
        }

        $queued = $this->queuedJobsByAssessment()[$qualityAssessment->id] ?? 0;
        if ($queued > 0) {
            return response()->json([
                'success' => false,
                'message' => "This assessment is still processing ({$queued} jobs in the queue). Wait for it to finish.",
            ], 409);
        }

        $pendingOnly = $request->boolean('pending_only');
        if ($pendingOnly && $qualityAssessment->pendingStudies()->count() === 0) {
            return $this->invalid('Every study in this assessment already has a result.');
        }

        ProcessQualityAssessment::dispatch($qualityAssessment, $pendingOnly);

        return response()->json(['success' => true, 'message' => 'Processing started in the background.']);
    }

    /** Excel file: one row per study, the score of each question and the total. */
    public function download(Project $project, QualityAssessment $qualityAssessment)
    {
        $this->authorizeAssessment($project, $qualityAssessment);

        $questions = QualityQuestionController::listFor($project);
        $scores = DB::table('study_quality_scores')->where('quality_assessment_id', $qualityAssessment->id)->get()
            ->groupBy('study_id')->map(fn ($rows) => $rows->keyBy('quality_question_id'));
        $studies = $qualityAssessment->eligibleStudies()->get(['id', 'custom_id', 'name'])->sortBy('custom_id', SORT_NATURAL);
        $ai = app(QualityAssessmentAi::class);

        $spreadsheet = new \PhpOffice\PhpSpreadsheet\Spreadsheet();
        $sheet = $spreadsheet->getActiveSheet();
        $sheet->setTitle('Quality assessment');

        $headers = ['Study ID', 'Study Name'];
        foreach ($questions as $q) {
            $headers[] = $q['custom_id'] . ($q['dimension'] ? ' (' . $q['dimension'] . ')' : '');
        }
        $headers[] = 'Total';
        $headers[] = 'Maximum';
        foreach ($questions as $q) {
            $headers[] = $q['custom_id'] . ' justification';
        }
        $sheet->fromArray($headers, null, 'A1');
        $last = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex(count($headers));
        $sheet->getStyle('A1:' . $last . '1')->applyFromArray([
            'font' => ['bold' => true, 'color' => ['rgb' => 'FFFFFF']],
            'fill' => ['fillType' => \PhpOffice\PhpSpreadsheet\Style\Fill::FILL_SOLID, 'startColor' => ['rgb' => '4472C4']],
        ]);

        $maxTotal = array_sum(array_column($questions, 'max_score'));
        $row = 2;
        foreach ($studies as $study) {
            $studyScores = $scores[$study->id] ?? collect();
            $values = [$study->custom_id, $study->name];
            $total = 0;
            foreach ($questions as $q) {
                $score = $studyScores[$q['id']]->score ?? null;
                $values[] = $score !== null ? (float) $score : '';
                $total += (float) ($score ?? 0);
            }
            $values[] = $studyScores->isEmpty() ? '' : $total;
            $values[] = $maxTotal;
            foreach ($questions as $q) {
                $values[] = $studyScores[$q['id']]->justification ?? '';
            }
            $sheet->fromArray($values, null, 'A' . $row, true);
            $row++;
        }

        // Second sheet: the questions and their scores
        $legend = $spreadsheet->createSheet();
        $legend->setTitle('Questions');
        $legend->fromArray(['Code', 'Dimension', 'Question', 'Score', 'When to apply'], null, 'A1');
        $legend->getStyle('A1:E1')->getFont()->setBold(true);
        $r = 2;
        foreach ($questions as $q) {
            foreach ($q['options'] as $option) {
                $legend->fromArray([$q['custom_id'], $q['dimension'], $q['question'], $option['score'], $option['description']], null, 'A' . $r, true);
                $r++;
            }
        }

        foreach ([$sheet, $legend] as $ws) {
            $columns = \PhpOffice\PhpSpreadsheet\Cell\Coordinate::columnIndexFromString($ws->getHighestColumn());
            for ($i = 1; $i <= $columns; $i++) {
                $ws->getColumnDimension(\PhpOffice\PhpSpreadsheet\Cell\Coordinate::stringFromColumnIndex($i))->setAutoSize(true);
            }
        }
        $sheet->getColumnDimension('B')->setAutoSize(false);
        $sheet->getColumnDimension('B')->setWidth(50);
        $spreadsheet->setActiveSheetIndex(0);

        $file = tempnam(sys_get_temp_dir(), 'xlsx');
        (new \PhpOffice\PhpSpreadsheet\Writer\Xlsx($spreadsheet))->save($file);

        return response()->download($file, 'quality_assessment_' . $qualityAssessment->id . '_' . date('Y-m-d_His') . '.xlsx', [
            'Content-Type' => 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
        ])->deleteFileAfterSend(true);
    }

    public function destroy(Project $project, QualityAssessment $qualityAssessment)
    {
        $this->authorizeAssessment($project, $qualityAssessment);
        $qualityAssessment->delete();

        return response()->json(['success' => true, 'message' => 'Assessment deleted.']);
    }

    private function invalid(string $message)
    {
        return response()->json(['success' => false, 'message' => $message], 422);
    }

    /**
     * Queued or running jobs per assessment id. The jobs serialize the assessment as a model
     * identifier: ...Models\QualityAssessment";s:2:"id";i:<N>;
     */
    private function queuedJobsByAssessment(): array
    {
        $counts = [];
        DB::table('jobs')->where('payload', 'like', '%ProcessQualityAssessment%')->pluck('payload')
            ->each(function ($payload) use (&$counts) {
                if (preg_match('/Models\W+QualityAssessment\W+s:2:\W+id\W+i:(\d+);/', $payload, $m)) {
                    $counts[(int) $m[1]] = ($counts[(int) $m[1]] ?? 0) + 1;
                }
            });

        return $counts;
    }
}

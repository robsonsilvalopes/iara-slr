<?php

namespace App\Http\Controllers;

use App\Sync\SyncWrites;
use App\Models\Project;
use App\Models\QualityQuestion;
use App\Services\QualityAssessmentAi;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\DB;
use Illuminate\Validation\ValidationException;

/**
 * Questions of a project's quality assessment: code, dimension, question and the scores it can
 * get (one or more, each with when to apply it). Owner and collaborators manage them, as the
 * data extraction fields.
 */
class QualityQuestionController extends Controller
{
    public static function hasAccess(Project $project): bool
    {
        return $project->user_id === Auth::id()
            || $project->collaborators()->where('user_id', Auth::id())->exists();
    }

    /** 403 without access, 404 when the project does not use the quality assessment phase. */
    public static function authorizeProject(Project $project): void
    {
        abort_unless(self::hasAccess($project), 403, 'Unauthorized access to this project.');
        abort_unless($project->quality_assessment, 404, 'Quality assessment is not enabled for this project.');
    }

    public function index(Project $project)
    {
        self::authorizeProject($project);

        return response()->json(['success' => true, 'data' => self::listFor($project)]);
    }

    /** The project's questions with their scores, ordered by code. */
    public static function listFor(Project $project): array
    {
        $ai = app(QualityAssessmentAi::class);

        return $project->qualityQuestions()->with('options')->get()
            ->sortBy(fn ($q) => $ai->keyFor($q), SORT_NATURAL)->values()
            ->map(fn (QualityQuestion $q) => [
                'id' => $q->id,
                'custom_id' => $ai->keyFor($q),
                'dimension' => $q->dimension,
                'question' => $q->question,
                'max_score' => $q->maxScore(),
                'options' => $q->options->map(fn ($o) => [
                    'score' => (float) $o->score,
                    'label' => $ai->formatScore($o->score),
                    'description' => $o->description,
                ])->values()->all(),
            ])->all();
    }

    public function store(Request $request, Project $project)
    {
        self::authorizeProject($project);
        $validated = $this->validated($request, $project);

        $question = DB::transaction(function () use ($project, $validated) {
            $question = $project->qualityQuestions()->create([
                'custom_id' => $validated['custom_id'] ?: QualityQuestion::generateNextCustomId($project->id),
                'dimension' => $validated['dimension'],
                'question' => $validated['question'],
            ]);
            $question->options()->createMany($validated['options']);

            return $question;
        });

        return response()->json(['success' => true, 'message' => 'Question created.', 'id' => $question->id]);
    }

    public function update(Request $request, Project $project, QualityQuestion $qualityQuestion)
    {
        self::authorizeProject($project);
        abort_unless($qualityQuestion->project_id === $project->id, 404);
        $validated = $this->validated($request, $project, $qualityQuestion);

        DB::transaction(function () use ($qualityQuestion, $validated, $project) {
            $qualityQuestion->update([
                'custom_id' => $validated['custom_id'] ?: QualityQuestion::generateNextCustomId($project->id),
                'dimension' => $validated['dimension'],
                'question' => $validated['question'],
            ]);
            // The scores are replaced; scores already given to studies are kept as they are
            SyncWrites::delete($qualityQuestion->options()->getQuery());
            $qualityQuestion->options()->createMany($validated['options']);
        });

        return response()->json(['success' => true, 'message' => 'Question updated.']);
    }

    public function destroy(Project $project, QualityQuestion $qualityQuestion)
    {
        self::authorizeProject($project);
        abort_unless($qualityQuestion->project_id === $project->id, 404);
        $qualityQuestion->delete();

        return response()->json(['success' => true, 'message' => 'Question deleted.']);
    }

    private function validated(Request $request, Project $project, ?QualityQuestion $current = null): array
    {
        $validated = $request->validate([
            'custom_id' => 'nullable|string|max:30',
            'dimension' => 'nullable|string|max:255',
            'question' => 'required|string',
            'options' => 'required|array|min:1|max:20',
            'options.*.score' => 'required|numeric|min:-999999|max:999999',
            'options.*.description' => 'nullable|string|max:5000',
        ], [
            'options.required' => 'Add at least one score.',
            'options.min' => 'Add at least one score.',
            'options.*.score.required' => 'Every score needs a value.',
            'options.*.score.numeric' => 'Scores must be numbers.',
        ]);

        $customId = trim((string) ($validated['custom_id'] ?? ''));
        if ($customId !== '' && $project->qualityQuestions()->where('custom_id', $customId)
            ->when($current, fn ($q) => $q->where('id', '!=', $current->id))->exists()) {
            throw ValidationException::withMessages(['custom_id' => "The code {$customId} is already used by another question."]);
        }

        $scores = array_map(fn ($o) => round((float) $o['score'], 2), $validated['options']);
        if (count($scores) !== count(array_unique($scores))) {
            throw ValidationException::withMessages(['options' => 'Each score of a question must be different.']);
        }

        return [
            'custom_id' => $customId,
            'dimension' => trim((string) ($validated['dimension'] ?? '')) ?: null,
            'question' => trim($validated['question']),
            'options' => array_map(fn ($o) => [
                'score' => round((float) $o['score'], 2),
                'description' => trim((string) ($o['description'] ?? '')) ?: null,
            ], $validated['options']),
        ];
    }
}

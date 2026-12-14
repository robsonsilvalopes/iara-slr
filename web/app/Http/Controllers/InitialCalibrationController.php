<?php

namespace App\Http\Controllers;

use App\Models\Project;
use App\Services\SampleCalibration;
use Illuminate\Http\JsonResponse;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;
use Illuminate\Support\Facades\Log;

/**
 * Sample calibration card of the Initial Selection page (see App\Services\SampleCalibration).
 */
class InitialCalibrationController extends Controller
{
    public function __construct(private SampleCalibration $calibration)
    {
    }

    private function hasAccess(Project $project): bool
    {
        return $project->user_id === Auth::id()
            || $project->collaborators()->where('user_id', Auth::id())->exists();
    }

    /** Access check, and the option must be on for changes. */
    private function guard(Project $project, bool $change = true): ?JsonResponse
    {
        if (!$this->hasAccess($project)) {
            return response()->json(['success' => false, 'message' => 'Unauthorized access to this project.'], 403);
        }
        if ($change && !$project->sample_calibration) {
            return response()->json(['success' => false, 'message' => 'Sample calibration is turned off for this project.'], 422);
        }

        return null;
    }

    public function show(Project $project)
    {
        if ($error = $this->guard($project, false)) {
            return $error;
        }

        return response()->json(['success' => true, 'data' => $this->calibration->state($project)]);
    }

    public function draw(Request $request, Project $project)
    {
        if ($error = $this->guard($project)) {
            return $error;
        }
        $validated = $request->validate([
            'fraction' => 'required|numeric|min:1|max:100',
            'seed' => 'nullable|integer|min:1|max:2147483647',
        ]);
        if ($project->initialCalibration()->exists()) {
            return response()->json(['success' => false, 'message' => 'The sample was already drawn. Enlarge it or start over.'], 422);
        }

        return $this->run(function () use ($project, $validated) {
            $calibration = $this->calibration->draw($project, $validated['fraction'] / 100, $validated['seed'] ?? null, Auth::user());

            return 'Sample drawn: ' . $calibration->studies()->count() . ' studies (seed ' . $calibration->seed . ').';
        });
    }

    public function enlarge(Request $request, Project $project)
    {
        if ($error = $this->guard($project)) {
            return $error;
        }
        $validated = $request->validate(['fraction' => 'required|numeric|min:1|max:100']);
        $calibration = $project->initialCalibration()->first();
        if (!$calibration) {
            return response()->json(['success' => false, 'message' => 'Draw the sample first.'], 422);
        }
        if ($calibration->approval) {
            return response()->json(['success' => false, 'message' => 'A configuration was already applied to the rest; the sample can no longer change.'], 422);
        }

        return $this->run(function () use ($calibration, $validated) {
            $added = $this->calibration->enlarge($calibration, $validated['fraction'] / 100);

            return $added . ' studies added to the sample. Screen them in the sample screenings; for AI screenings use "Process pending".';
        });
    }

    public function settings(Request $request, Project $project)
    {
        if ($error = $this->guard($project)) {
            return $error;
        }
        $validated = $request->validate([
            'recall' => 'required|numeric|min:0|max:1',
            'kappa' => 'required|numeric|min:-1|max:1',
            'min_included' => 'required|integer|min:1|max:100000',
            'margin' => 'required|numeric|min:0|max:0.5',
            'fraction' => 'nullable|numeric|min:1|max:100',
            'require_ci' => 'nullable|boolean',
        ]);
        $current = $this->calibration->settings($project);
        $validated['fraction'] = isset($validated['fraction']) ? $validated['fraction'] / 100 : $current['fraction'];
        $validated['require_ci'] = $request->boolean('require_ci');
        $project->update(['calibration_settings' => SampleCalibration::sanitizeSettings($validated)]);

        return response()->json(['success' => true, 'message' => 'Thresholds saved.', 'data' => $this->calibration->state($project)]);
    }

    public function apply(Request $request, Project $project)
    {
        if ($error = $this->guard($project)) {
            return $error;
        }
        $validated = $request->validate([
            'screening_id' => 'required|integer',
            'confirm' => 'nullable|boolean',
            'runs' => 'nullable|integer|min:1|max:3',
        ]);
        $calibration = $project->initialCalibration()->first();
        if (!$calibration) {
            return response()->json(['success' => false, 'message' => 'Draw the sample first.'], 422);
        }

        return $this->run(function () use ($calibration, $validated, $request) {
            $created = $this->calibration->apply($calibration, (int) $validated['screening_id'], Auth::user(),
                $request->boolean('confirm'), (int) ($validated['runs'] ?? 1));

            return count($created) === 1
                ? 'Screening "' . $created[0]->nome . '" created for the rest of the studies. Processing started.'
                : count($created) . ' runs created for the rest of the studies. Processing started.';
        });
    }

    public function consolidate(Project $project)
    {
        if ($error = $this->guard($project)) {
            return $error;
        }
        $calibration = $project->initialCalibration()->first();
        if (!$calibration) {
            return response()->json(['success' => false, 'message' => 'Draw the sample first.'], 422);
        }

        return $this->run(function () use ($calibration) {
            $s = $this->calibration->consolidate($calibration, Auth::user());

            return "Consolidated: {$s['included']} included, {$s['excluded']} excluded, {$s['review']} for human review (N/A), "
                . "{$s['kept_human']} human decisions kept" . ($s['pending'] ? ", {$s['pending']} still without an AI response" : '') . '.';
        });
    }

    /**
     * Start over: delete the sample. Only while no screening uses it (delete them first).
     */
    public function destroy(Project $project)
    {
        if ($error = $this->guard($project)) {
            return $error;
        }
        if ($project->user_id !== Auth::id()) {
            return response()->json(['success' => false, 'message' => 'Only the project owner can delete the sample.'], 403);
        }
        $calibration = $project->initialCalibration()->first();
        if (!$calibration) {
            return response()->json(['success' => false, 'message' => 'There is no sample.'], 422);
        }
        if ($calibration->screenings()->exists()) {
            return response()->json(['success' => false, 'message' => 'Delete the screenings of the sample and of the rest first.'], 422);
        }
        $calibration->delete();

        return response()->json(['success' => true, 'message' => 'Sample deleted.', 'data' => $this->calibration->state($project)]);
    }

    private function run(callable $action): JsonResponse
    {
        try {
            $message = $action();
        } catch (\RuntimeException $e) {
            return response()->json(['success' => false, 'message' => $e->getMessage()], 422);
        } catch (\Throwable $e) {
            Log::error('InitialCalibrationController: ' . $e->getMessage(), ['trace' => $e->getTraceAsString()]);

            return response()->json(['success' => false, 'message' => 'Error: ' . $e->getMessage()], 500);
        }

        return response()->json(['success' => true, 'message' => $message, 'data' => $this->calibration->state(request()->route('project')->refresh())]);
    }
}

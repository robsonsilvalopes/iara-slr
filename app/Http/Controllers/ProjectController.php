<?php

namespace App\Http\Controllers;

use App\Models\Project;
use App\Models\User;
use App\Sync\Revisions;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Auth;

class ProjectController extends Controller
{
    /**
     * Check if the authenticated user has access to the project (owner or collaborator)
     */
    private function hasAccess(Project $project): bool
    {
        $userId = Auth::id();
        
        // Check if user is the owner
        if ($project->user_id === $userId) {
            return true;
        }
        
        // Check if user is a collaborator
        return $project->collaborators()->where('user_id', $userId)->exists();
    }

    /**
     * Check if the authenticated user is the owner of the project
     */
    private function isOwner(Project $project): bool
    {
        return $project->user_id === Auth::id();
    }

    public function index(Request $request)
    {
        if ($request->ajax() || $request->wantsJson() || $request->expectsJson()) {
            $user = Auth::user();
            $projects = Project::where('user_id', $user->id)
                ->orWhereHas('collaborators', function($q) use ($user) {
                    $q->where('user_id', $user->id);
                })
                ->orderBy('name', 'asc')
                ->get(['id', 'name']);
            
            return response()->json($projects);
        }
        
        // This route is not used, but kept for consistency
        return redirect()->route('home');
    }

    public function show(Project $project)
    {
        // Ensure user has access to the project (owner or collaborator)
        if (!$this->hasAccess($project)) {
            abort(403, 'Unauthorized access to this project.');
        }
        
        // Research questions, search strings and criteria are listed on the page; studies are loaded via AJAX
        $project->load('researchQuestions', 'searchStrings', 'inclusionCriterias', 'exclusionCriterias');

        // Phase statistics for the progress cards, the Sankey diagram and the review steps menu
        $statistics = app(\App\Services\ProjectStatistics::class)->compute($project);

        $steps = app(\App\Services\ProjectSteps::class)->build($project, $statistics);

        return view('content.projects.show', compact('project', 'statistics', 'steps'));
    }

    /** Sections a project export can contain, by request key. */
    public const EXPORT_SECTIONS = [
        'protocol' => 'Protocol',
        'question_framework' => 'Research Question Framework',
        'search_strings' => 'Search Strings',
        'research_questions' => 'Research Questions',
        'inclusion_criteria' => 'Inclusion Criteria',
        'exclusion_criteria' => 'Exclusion Criteria',
        'prompt_templates' => 'Prompt Templates',
        'quality_assessment' => 'Quality Assessment',
        'sample_calibration' => 'Sample Calibration',
    ];

    /**
     * Download the chosen sections of the project's planning as a JSON file.
     */
    public function export(Request $request, Project $project)
    {
        if (!$this->hasAccess($project)) {
            abort(403, 'Unauthorized access to this project.');
        }

        $validated = $request->validate([
            'sections' => 'required|array|min:1',
            'sections.*' => ['string', \Illuminate\Validation\Rule::in(array_keys(self::EXPORT_SECTIONS))],
        ], [
            'sections.required' => 'Select at least one item to export.',
        ]);
        $sections = array_values(array_intersect(array_keys(self::EXPORT_SECTIONS), $validated['sections']));

        $data = [
            'format' => 'ai-litreview-project',
            'version' => 1,
            'exported_at' => now()->toIso8601String(),
            'project' => ['name' => $project->name],
            'sections' => $sections,
        ];

        foreach ($sections as $section) {
            $data[$section] = match ($section) {
                'protocol' => [
                    'description' => $project->description,
                    'objective' => $project->objetivo,
                    'research_time_interval' => $project->research_time_interval,
                    'area' => $project->area,
                    'type_of_publication' => $project->type_of_publication,
                ],
                'question_framework' => [
                    'framework' => $project->question_framework,
                    'elements' => $project->question_framework_elements ?? [],
                    'search_date_limit' => (bool) $project->search_date_limit,
                    'search_date_from' => $project->search_date_from?->format('Y-m-d'),
                    'search_date_to' => $project->search_date_to?->format('Y-m-d'),
                ],
                'search_strings' => $project->searchStrings()->orderBy('id')
                    ->get(['database', 'api_source', 'string'])->toArray(),
                'research_questions' => $project->researchQuestions()->orderBy('id')
                    ->get(['custom_id', 'research_question', 'answer'])->toArray(),
                'inclusion_criteria' => $project->inclusionCriterias()->orderBy('id')
                    ->get(['custom_id', 'inclusion_criteria'])->toArray(),
                'exclusion_criteria' => $project->exclusionCriterias()->orderBy('id')
                    ->get(['custom_id', 'exclusion_criteria'])->toArray(),
                'prompt_templates' => $project->templates()->orderBy('type')->orderBy('id')
                    ->get(['name', 'type', 'template'])->toArray(),
                'quality_assessment' => [
                    'enabled' => (bool) $project->quality_assessment,
                    'questions' => array_map(fn ($q) => [
                        'custom_id' => $q['custom_id'],
                        'dimension' => $q['dimension'],
                        'question' => $q['question'],
                        'options' => array_map(fn ($o) => ['score' => $o['score'], 'description' => $o['description']], $q['options']),
                    ], QualityQuestionController::listFor($project)),
                ],
                'sample_calibration' => [
                    'enabled' => (bool) $project->sample_calibration,
                    'thresholds' => app(\App\Services\SampleCalibration::class)->settings($project),
                ],
            };
        }

        $slug = \Illuminate\Support\Str::slug($project->name) ?: 'project';
        $filename = $slug . '-export-' . now()->format('Y-m-d') . '.json';

        return response()->streamDownload(function () use ($data) {
            echo json_encode($data, JSON_PRETTY_PRINT | JSON_UNESCAPED_UNICODE | JSON_UNESCAPED_SLASHES);
        }, $filename, ['Content-Type' => 'application/json; charset=utf-8']);
    }

    /**
     * Import the chosen sections of a project export file into this project (owner only).
     */
    public function import(Request $request, Project $project, \App\Services\ProjectImporter $importer)
    {
        if (!$this->isOwner($project)) {
            return response()->json(['success' => false, 'message' => 'Only the project owner can import.'], 403);
        }

        $validated = $request->validate([
            'file' => 'required|file|max:10240',
            'sections' => 'required|array|min:1',
            'sections.*' => ['string', \Illuminate\Validation\Rule::in(array_keys(self::EXPORT_SECTIONS))],
        ], [
            'sections.required' => 'Select at least one item to import.',
        ]);

        $data = $this->readExportFile($validated['file']);
        if ($data === null) {
            return response()->json(['success' => false, 'message' => self::NOT_AN_EXPORT], 422);
        }

        $sections = array_values(array_intersect(array_keys(self::EXPORT_SECTIONS), $validated['sections']));
        $summary = $importer->import($project, $data, $sections, Auth::id());

        if ($summary === []) {
            return response()->json(['success' => false, 'message' => 'The file has none of the selected items.'], 422);
        }

        return response()->json([
            'success' => true,
            'message' => 'Project data imported.',
            'summary' => collect($summary)->map(fn ($result, $key) => [
                'label' => self::EXPORT_SECTIONS[$key],
                'result' => $result,
            ])->values(),
        ]);
    }

    /**
     * Download the field reference of the project export JSON, as Markdown.
     */
    public function exportFormat()
    {
        $markdown = view('content.projects.export-format', [
            'format' => \App\Services\ProjectImporter::FORMAT,
            'sections' => self::EXPORT_SECTIONS,
            'frameworks' => \App\Services\QuestionFramework::FRAMEWORKS,
            'apiSources' => \App\Models\SearchString::API_SOURCES,
            'templateTypes' => [
                'initial' => 'initial screening, titles and abstracts',
                'final' => 'final screening, full texts',
                'extraction' => 'data extraction',
                'quality' => 'quality assessment',
            ],
        ])->render();

        return response()->streamDownload(function () use ($markdown) {
            echo $markdown;
        }, 'project-export-format.md', ['Content-Type' => 'text/markdown; charset=utf-8']);
    }

    private const NOT_AN_EXPORT ='The file is not a project export of this application.';

    /**
     * The decoded project export file, or null when the file is not one.
     */
    private function readExportFile(\Illuminate\Http\UploadedFile $file): ?array
    {
        $data = json_decode((string) file_get_contents($file->getRealPath()), true);

        return is_array($data) && ($data['format'] ?? null) === \App\Services\ProjectImporter::FORMAT ? $data : null;
    }

    /**
     * Create a project; with an export file, the chosen sections of it are imported into the new
     * project (the protocol comes in the form fields, which the page fills from the file).
     */
    public function store(Request $request, \App\Services\ProjectImporter $importer)
    {
        $importSections = array_diff(array_keys(self::EXPORT_SECTIONS), ['protocol']);
        $request->validate([
            'import_file' => 'nullable|file|max:10240',
            'import_sections' => 'nullable|array',
            'import_sections.*' => ['string', \Illuminate\Validation\Rule::in($importSections)],
        ]);
        $importData = null;
        if ($request->hasFile('import_file')) {
            $importData = $this->readExportFile($request->file('import_file'));
            if ($importData === null) {
                return response()->json(['success' => false, 'message' => self::NOT_AN_EXPORT], 422);
            }
        }

        try {
            $validated = $request->validate([
                'name' => 'required|string|max:255',
                'description' => 'nullable|string',
                'objetivo' => 'nullable|string',
                'research_time_interval' => 'nullable|string|max:255',
                'area' => 'nullable|string|max:255',
                'type_of_publication' => 'nullable|string|max:255',
                'quality_assessment' => 'nullable|boolean',
                'sample_calibration' => 'nullable|boolean',
            ]);

            // Associate project with authenticated user
            $validated['user_id'] = Auth::id();
            $validated['quality_assessment'] = $request->boolean('quality_assessment');
            $validated['sample_calibration'] = $request->boolean('sample_calibration');
            $project = \Illuminate\Support\Facades\DB::transaction(function () use ($validated, $importData, $request, $importSections, $importer) {
                $project = Project::create($validated);

                // Add project owner as collaborator automatically
                $project->collaborators()->syncWithoutDetaching([Auth::id()]);

                if ($importData !== null) {
                    $sections = array_values(array_intersect($importSections, (array) $request->input('import_sections', [])));
                    $importer->import($project, $importData, $sections, Auth::id());
                }

                return $project;
            });
            $project->refresh(); // Ensure we have the latest data including ID

            // Clear menu cache for the current user
            Cache::forget('menu_data_user_' . Auth::id());

            return response()->json([
                'success' => true,
                'message' => 'Project created successfully',
                'project' => [
                    'id' => $project->id,
                    'name' => $project->name,
                    'description' => $project->description,
                    'objetivo' => $project->objetivo,
                    'research_time_interval' => $project->research_time_interval,
                    'area' => $project->area,
                    'type_of_publication' => $project->type_of_publication,
                'quality_assessment' => (bool) $project->quality_assessment,
                'sample_calibration' => (bool) $project->sample_calibration,
                ]
            ]);
        } catch (\Illuminate\Validation\ValidationException $e) {
            throw $e;
        } catch (\Illuminate\Database\QueryException $e) {
            return response()->json([
                'success' => false,
                'message' => 'Database error: Unable to create project. Please check database connection.',
                'error' => config('app.debug') ? $e->getMessage() : null
            ], 500);
        } catch (\Exception $e) {
            return response()->json([
                'success' => false,
                'message' => 'Error creating project. Please try again.',
                'error' => config('app.debug') ? $e->getMessage() : null
            ], 500);
        }
    }

    public function update(Request $request, Project $project)
    {
        // Only the owner can update the project
        if (!$this->isOwner($project)) {
            return response()->json([
                'success' => false,
                'message' => 'Unauthorized access to this project.'
            ], 403);
        }

        $validated = $request->validate([
            'name' => 'required|string|max:255',
            'description' => 'nullable|string',
            'objetivo' => 'nullable|string',
            'research_time_interval' => 'nullable|string|max:255',
            'area' => 'nullable|string|max:255',
            'type_of_publication' => 'nullable|string|max:255',
            'quality_assessment' => 'nullable|boolean',
            'sample_calibration' => 'nullable|boolean',
        ]);
        // Kept as they are when the form does not send them
        foreach (['quality_assessment', 'sample_calibration'] as $flag) {
            if ($request->has($flag)) {
                $validated[$flag] = $request->boolean($flag);
            } else {
                unset($validated[$flag]);
            }
        }

        $project->update($validated);
        $project->refresh();

        // Clear menu cache for the current user
        Cache::forget('menu_data_user_' . Auth::id());

        return response()->json([
            'success' => true,
            'message' => 'Project updated successfully',
            'project' => [
                'id' => $project->id,
                'name' => $project->name,
                'description' => $project->description,
                'objetivo' => $project->objetivo,
                'research_time_interval' => $project->research_time_interval,
                'area' => $project->area,
                'type_of_publication' => $project->type_of_publication,
                'quality_assessment' => (bool) $project->quality_assessment,
                'sample_calibration' => (bool) $project->sample_calibration,
            ]
        ]);
    }

    public function destroy(Request $request, Project $project)
    {
        // Only the owner can delete the project
        if (!$this->isOwner($project)) {
            return response()->json([
                'success' => false,
                'message' => 'Unauthorized access to this project.'
            ], 403);
        }

        $validated = $request->validate([
            'confirmation_name' => 'required|string',
        ]);

        if ($validated['confirmation_name'] !== $project->name) {
            return response()->json([
                'success' => false,
                'message' => 'Project name does not match'
            ], 422);
        }

        $project->delete();

        // Clear menu cache for the current user
        Cache::forget('menu_data_user_' . Auth::id());

        return response()->json([
            'success' => true,
            'message' => 'Project deleted successfully'
        ]);
    }

    public function studies(Project $project)
    {
        // Ensure user has access to the project (owner or collaborator)
        if (!$this->hasAccess($project)) {
            abort(403, 'Unauthorized access to this project.');
        }
        
        // Load all studies for this project
        $project->load('studies');

        // Databases registered with the search strings, offered as the origin of BibTeX/RIS imports
        $searchStrings = $project->searchStrings()->orderBy('database')->get();

        $studyDatabases = $project->studyDatabases();

        return view('content.projects.studies', compact('project', 'searchStrings', 'studyDatabases'));
    }

    /**
     * Get collaborators for a project
     */
    public function getCollaborators(Project $project)
    {
        // Ensure user has access to the project (owner or collaborator)
        if (!$this->hasAccess($project)) {
            return response()->json([
                'success' => false,
                'message' => 'Unauthorized access to this project.'
            ], 403);
        }

        // Get all collaborators
        $collaborators = $project->collaborators()->get();
        
        // Get project owner
        $owner = $project->user;
        
        // Combine owner and collaborators, ensuring owner is first
        $allUsers = collect([$owner])->merge($collaborators)->unique('id')->map(function ($user) use ($project) {
            return [
                'id' => $user->id,
                'name' => $user->name,
                'email' => $user->email,
                'is_owner' => $user->id === $project->user_id,
            ];
        });

        return response()->json([
            'success' => true,
            'data' => $allUsers->values()
        ]);
    }

    /**
     * Add a collaborator to a project
     */
    public function addCollaborator(Request $request, Project $project)
    {
        // Only the owner can add collaborators
        if (!$this->isOwner($project)) {
            return response()->json([
                'success' => false,
                'message' => 'Unauthorized access to this project.'
            ], 403);
        }

        $validated = $request->validate([
            'email' => 'required|email',
        ]);

        // Find user by email
        $user = User::where('email', $validated['email'])->first();

        if (!$user) {
            return response()->json([
                'success' => false,
                'message' => 'User with this email not found in the system.'
            ], 404);
        }

        // Don't allow adding the project owner as a collaborator (they're already the owner)
        if ($user->id === $project->user_id) {
            return response()->json([
                'success' => false,
                'message' => 'The project owner cannot be added as a collaborator.'
            ], 422);
        }

        // Check if user is already a collaborator
        if ($project->collaborators()->where('user_id', $user->id)->exists()) {
            return response()->json([
                'success' => false,
                'message' => 'This user is already a collaborator on this project.'
            ], 422);
        }

        // Add collaborator
        $project->collaborators()->attach($user->id);
        // A project synced with the desktop gives the new member a reviewer
        app(Revisions::class)->memberAdded($project->id, $user->id);

        return response()->json([
            'success' => true,
            'message' => 'Collaborator added successfully.',
            'collaborator' => [
                'id' => $user->id,
                'name' => $user->name,
                'email' => $user->email,
                'is_owner' => false,
            ]
        ]);
    }

    /**
     * Remove a collaborator from a project
     */
    public function removeCollaborator(Request $request, Project $project, User $user)
    {
        // Only the owner can remove collaborators
        if (!$this->isOwner($project)) {
            return response()->json([
                'success' => false,
                'message' => 'Unauthorized access to this project.'
            ], 403);
        }

        // Don't allow removing the project owner
        if ($user->id === $project->user_id) {
            return response()->json([
                'success' => false,
                'message' => 'Cannot remove the project owner.'
            ], 422);
        }

        // Check if user is a collaborator
        if (!$project->collaborators()->where('user_id', $user->id)->exists()) {
            return response()->json([
                'success' => false,
                'message' => 'This user is not a collaborator on this project.'
            ], 404);
        }

        // Remove collaborator
        $project->collaborators()->detach($user->id);

        return response()->json([
            'success' => true,
            'message' => 'Collaborator removed successfully.'
        ]);
    }
}

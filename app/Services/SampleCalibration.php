<?php

namespace App\Services;

use App\Sync\SyncWrites;
use App\Models\InitialCalibration;
use App\Models\InitialScreening;
use App\Models\Project;
use App\Models\Study;
use App\Models\User;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;
use Random\Engine\Mt19937;
use Random\Randomizer;

/**
 * Sample calibration of the initial selection (title and abstract).
 *
 * 1. A random sample of the studies kept after the duplicates phase is drawn (fraction and seed recorded).
 * 2. People screen the sample; the study's own initial selection decision is the reference.
 * 3. AI screening configurations run on the sample only.
 * 4. Each configuration is compared with the reference (recall, precision, Cohen's kappa, accuracy,
 *    with 95% bootstrap intervals) and gets a seal: approved, borderline, rejected or insufficient sample.
 * 5. An approved configuration is run over the rest of the studies (out of the sample).
 * 6. Consolidation records the AI decisions on the rest, sending doubtful cases to human review (N/A).
 *
 * Based on Heller, Ziegler & Stoeger (2026), Systematic Reviews 15:314, doi:10.1186/s13643-026-03397-2.
 */
class SampleCalibration
{
    public const DEFAULTS = [
        'recall' => 0.90,
        'kappa' => 0.80,
        'min_included' => 30,
        'margin' => 0.03,
        'fraction' => 0.20,
        // Stricter option: the lower bound of the 95% interval must also reach the thresholds
        'require_ci' => false,
    ];

    public const BOOTSTRAP_RESAMPLES = 1000;

    /** The study the workflow and the default thresholds come from (PRISMA item 8). */
    public const REFERENCE = 'Heller F, Ziegler A, Stoeger H. Systematically evaluating LLM-based title-abstract screening configurations: '
        . 'toward a workflow for systematic reviews. Systematic Reviews. 2026;15:314. doi:10.1186/s13643-026-03397-2';

    public const SEALS = [
        'approved' => 'Approved',
        'borderline' => 'Borderline',
        'rejected' => 'Rejected',
        'insufficient' => 'Insufficient sample',
        'waiting_reference' => 'Waiting for the human decisions',
        'processing' => 'Processing',
    ];

    public const ORIGINS = [
        'human' => 'Human',
        'ai' => 'AI (sample calibration)',
        'review' => 'Flagged by the AI for human review',
        'reviewed' => 'Human review of an AI decision',
        'na_bulk' => 'Included with "include all N/A"',
    ];

    public const REVIEW_REASONS = [
        'weak_exclusion' => 'weak exclusion (no criterion with an extreme score)',
        'unparsed' => 'the AI response could not be interpreted',
        'disagreement' => 'the repeated runs disagree',
    ];

    public function __construct(private AiScreeningCriteria $criteria)
    {
    }

    /**
     * The project's thresholds, defaults filled in.
     */
    public function settings(Project $project): array
    {
        return self::sanitizeSettings($project->calibration_settings ?? []);
    }

    /**
     * Keep only valid threshold values (used for the settings form and the project import).
     */
    public static function sanitizeSettings($input): array
    {
        $input = is_array($input) ? $input : [];
        $out = self::DEFAULTS;
        foreach (['recall', 'kappa', 'margin', 'fraction'] as $key) {
            if (isset($input[$key]) && is_numeric($input[$key])) {
                $out[$key] = (float) $input[$key];
            }
        }
        if (isset($input['min_included']) && is_numeric($input['min_included'])) {
            $out['min_included'] = (int) $input['min_included'];
        }
        if (array_key_exists('require_ci', $input)) {
            $out['require_ci'] = filter_var($input['require_ci'], FILTER_VALIDATE_BOOLEAN);
        }
        $out['recall'] = min(1, max(0, $out['recall']));
        $out['kappa'] = min(1, max(-1, $out['kappa']));
        $out['margin'] = min(0.5, max(0, $out['margin']));
        $out['fraction'] = min(1, max(0.01, $out['fraction']));
        $out['min_included'] = min(100000, max(1, $out['min_included']));

        return $out;
    }

    /** Ids of the studies that can be screened (kept after the duplicates phase), ascending. */
    public function eligibleIds(Project $project): array
    {
        return Study::where('project_id', $project->id)
            ->where('status_duplicados_exclusao', 1)
            ->orderBy('id')
            ->pluck('id')
            ->map(fn ($id) => (int) $id)
            ->all();
    }

    /**
     * Seeded random order of the eligible studies: the same seed and the same studies give the same draw.
     */
    public static function permutation(array $ids, int $seed): array
    {
        sort($ids);

        return (new Randomizer(new Mt19937($seed)))->shuffleArray($ids);
    }

    public static function sampleSize(int $eligible, float $fraction): int
    {
        return $eligible === 0 ? 0 : min($eligible, max(1, (int) ceil($eligible * $fraction)));
    }

    /**
     * Draw the sample of a project that has none yet.
     */
    public function draw(Project $project, float $fraction, ?int $seed, User $user): InitialCalibration
    {
        $ids = $this->eligibleIds($project);
        if (!$ids) {
            throw new \RuntimeException('There are no studies kept after the duplicates phase to sample.');
        }
        $seed = $seed ?? random_int(1, 2147483647);
        $sample = array_slice(self::permutation($ids, $seed), 0, self::sampleSize(count($ids), $fraction));

        return DB::transaction(function () use ($project, $fraction, $seed, $user, $sample) {
            $calibration = InitialCalibration::create([
                'project_id' => $project->id,
                'sample_fraction' => $fraction,
                'seed' => $seed,
                'created_by' => $user->id,
            ]);
            $this->insertSample($calibration, $sample, 1);

            return $calibration;
        });
    }

    /**
     * Enlarge the sample to a larger fraction, keeping the studies already drawn: the next studies
     * of the same seeded order are added.
     */
    public function enlarge(InitialCalibration $calibration, float $fraction): int
    {
        if ($fraction <= $calibration->sample_fraction) {
            throw new \RuntimeException('The new fraction must be larger than the current one (' . round($calibration->sample_fraction * 100, 2) . '%).');
        }
        $project = $calibration->project;
        $ids = $this->eligibleIds($project);
        $current = DB::table('initial_calibration_study')->where('initial_calibration_id', $calibration->id)
            ->pluck('study_id')->map(fn ($id) => (int) $id)->all();
        $currentSet = array_flip($current);
        $target = self::sampleSize(count($ids), $fraction);
        $missing = $target - count(array_filter($ids, fn ($id) => isset($currentSet[$id])));

        $added = [];
        foreach (self::permutation($ids, $calibration->seed) as $id) {
            if ($missing <= 0) {
                break;
            }
            if (!isset($currentSet[$id])) {
                $added[] = $id;
                $missing--;
            }
        }

        DB::transaction(function () use ($calibration, $fraction, $added, $current) {
            $calibration->update(['sample_fraction' => $fraction]);
            $this->insertSample($calibration, $added, count($current) + 1);
        });

        return count($added);
    }

    private function insertSample(InitialCalibration $calibration, array $studyIds, int $firstPosition): void
    {
        $now = now();
        foreach (array_chunk($studyIds, 500) as $offset => $chunk) {
            SyncWrites::insert('initial_calibration_study', array_map(fn ($id, $i) => [
                'initial_calibration_id' => $calibration->id,
                'study_id' => $id,
                'position' => $firstPosition + $offset * 500 + $i,
                'created_at' => $now,
                'updated_at' => $now,
            ], $chunk, array_keys($chunk)));
        }
    }

    /** Ids of the sample's studies that are still eligible. */
    public function sampleIds(InitialCalibration $calibration): array
    {
        return DB::table('initial_calibration_study')
            ->join('studies', 'studies.id', '=', 'initial_calibration_study.study_id')
            ->where('initial_calibration_id', $calibration->id)
            ->where('studies.status_duplicados_exclusao', 1)
            ->pluck('studies.id')->map(fn ($id) => (int) $id)->all();
    }

    /**
     * Everything the calibration card shows.
     */
    public function state(Project $project): array
    {
        $settings = $this->settings($project);
        $calibration = $project->initialCalibration()->first();
        $eligible = count($this->eligibleIds($project));

        $base = [
            'enabled' => (bool) $project->sample_calibration,
            'settings' => $settings,
            'eligible' => $eligible,
            'calibration' => null,
            'pending_review' => $this->pendingReviewCount($project),
        ];
        if (!$calibration) {
            $base['stage'] = 'draw';

            return $base;
        }

        $evaluation = $this->evaluate($calibration, $settings);
        $restScreenings = $calibration->screenings()->where('scope', 'rest')->orderBy('id')->get();
        $restIds = $calibration->approval['rest_screening_ids'] ?? [];
        $restTotal = max(0, $eligible - $evaluation['sample_size']);

        $base['calibration'] = [
            'id' => $calibration->id,
            'fraction' => $calibration->sample_fraction,
            'seed' => $calibration->seed,
            'created_at' => $calibration->created_at?->format('Y-m-d H:i'),
            'created_by' => $calibration->creator?->name,
            'sample_size' => $evaluation['sample_size'],
            'rest_size' => $restTotal,
            'reference' => $evaluation['reference'],
            'humans' => $evaluation['humans'],
            'configs' => $evaluation['configs'],
            'suggested_id' => $evaluation['suggested_id'],
            'approval' => $calibration->approval ? $calibration->approval + [
                'screening_id' => $calibration->approved_screening_id,
                'approved_by' => $calibration->approver?->name,
                'approved_at' => $calibration->approved_at?->format('Y-m-d H:i'),
            ] : null,
            'rest_screenings' => $restScreenings->map(function (InitialScreening $s) use ($restIds) {
                $done = DB::table('initial_screening_study')->where('initial_screening_id', $s->id)
                    ->whereIn('study_id', $s->scopedStudies()->select('id'))
                    ->where(fn ($q) => $q->whereNotNull('status')->orWhereNotNull('output_ai'))
                    ->count();

                return [
                    'id' => $s->id,
                    'name' => $s->nome,
                    'current' => in_array($s->id, $restIds, true),
                    'processed' => $done,
                    'total' => $s->scopedStudies()->count(),
                ];
            })->values()->all(),
            'consolidation' => $calibration->consolidation ? $calibration->consolidation + [
                'by' => $calibration->consolidator?->name,
                'at' => $calibration->consolidated_at?->format('Y-m-d H:i'),
            ] : null,
            'has_screenings' => $calibration->screenings()->exists(),
        ];
        $base['stage'] = $this->stageOf($base['calibration']);

        return $base;
    }

    /**
     * The step the calibration is in: draw, humans, ai, evaluate, apply, consolidate, done.
     */
    private function stageOf(array $c): string
    {
        if ($c['consolidation']) {
            return 'done';
        }
        if ($c['approval']) {
            return 'consolidate';
        }
        if ($c['reference']['decided'] < $c['sample_size'] || count($c['humans']['screenings']) < 2) {
            return 'humans';
        }
        if (!$c['configs']) {
            return 'ai';
        }

        return $c['suggested_id'] ? 'apply' : 'evaluate';
    }

    /**
     * A short description of where the calibration is, for the review steps menu.
     */
    public function summary(Project $project): string
    {
        $calibration = $project->initialCalibration()->first();
        if (!$calibration) {
            return 'Calibration: no sample drawn';
        }
        if ($calibration->consolidated_at) {
            $pending = $this->pendingReviewCount($project);

            return 'Calibration: consolidated' . ($pending ? ', ' . $pending . ' to review' : '');
        }
        if ($calibration->approved_screening_id || $calibration->approval) {
            return 'Calibration: approved, running on the rest';
        }
        $sample = $this->sampleIds($calibration);
        $decided = Study::whereIn('id', $sample)->whereNotNull('status_selecao_inicial')->count();

        return 'Calibration: ' . $decided . ' of ' . count($sample) . ' sample studies decided';
    }

    /**
     * Compare each AI screening of the sample with the human reference decisions.
     */
    public function evaluate(InitialCalibration $calibration, ?array $settings = null): array
    {
        $settings = $settings ?? $this->settings($calibration->project);
        $sampleIds = $this->sampleIds($calibration);
        $n = count($sampleIds);

        $reference = Study::whereIn('id', $sampleIds)->pluck('status_selecao_inicial', 'id')
            ->map(fn ($v) => $v === null ? null : (bool) $v)->all();
        $decided = count(array_filter($reference, fn ($v) => $v !== null));
        $included = count(array_filter($reference, fn ($v) => $v === true));
        $complete = $n > 0 && $decided === $n;

        $screenings = $calibration->screenings()->where('scope', 'sample')->with(['aiModel', 'template', 'responsavel'])->orderBy('id')->get();
        $humans = $this->humanAgreement($screenings->where('tipo', 'Human')->values(), $sampleIds);

        $configs = [];
        foreach ($screenings->where('tipo', '!=', 'Human') as $screening) {
            $configs[] = $this->evaluateConfig($screening, $sampleIds, $reference, $complete, $included, $settings, $calibration->seed);
        }

        // Suggest the approved (then borderline) one with the highest recall, then kappa, then the lowest cost
        $candidates = array_filter($configs, fn ($c) => in_array($c['seal'], ['approved', 'borderline'], true));
        usort($candidates, fn ($a, $b) => [($a['seal'] === 'approved' ? 0 : 1), -$a['metrics']['recall'], -$a['metrics']['kappa'], $a['cost']]
            <=> [($b['seal'] === 'approved' ? 0 : 1), -$b['metrics']['recall'], -$b['metrics']['kappa'], $b['cost']]);

        return [
            'sample_size' => $n,
            'reference' => [
                'decided' => $decided,
                'included' => $included,
                'excluded' => $decided - $included,
                'complete' => $complete,
                'min_included' => $settings['min_included'],
            ],
            'humans' => $humans,
            'configs' => $configs,
            'suggested_id' => $candidates ? $candidates[0]['id'] : null,
            'settings' => $settings,
        ];
    }

    private function evaluateConfig(InitialScreening $screening, array $sampleIds, array $reference, bool $complete,
        int $included, array $settings, int $seed): array
    {
        $rows = DB::table('initial_screening_study')->where('initial_screening_id', $screening->id)
            ->whereIn('study_id', $sampleIds)
            ->get(['study_id', 'status', 'output_ai', 'cost', 'total_tokens', 'total_duration'])
            ->keyBy('study_id');
        $processed = $rows->filter(fn ($r) => $r->status !== null || $r->output_ai !== null)->count();
        $unparsed = $rows->filter(fn ($r) => $r->status === null && $r->output_ai !== null)->count();

        $config = [
            'id' => $screening->id,
            'name' => $screening->nome,
            'type' => $screening->tipo,
            'model' => $screening->aiModel?->name,
            'template' => $screening->template?->name,
            'temperature' => $screening->temperature,
            'reasoning_effort' => $screening->reasoning_effort,
            'responsible' => $screening->responsavel?->name,
            'processed' => $processed,
            'total' => count($sampleIds),
            'unparsed' => $unparsed,
            'cost' => round((float) $rows->sum('cost'), 6),
            'tokens' => (int) $rows->sum('total_tokens'),
            'metrics' => null,
            'ci' => null,
            'seal' => 'processing',
            'reasons' => [],
        ];

        if ($processed < count($sampleIds)) {
            return $config;
        }

        // An answer that could not be interpreted counts as an inclusion (it would go to human review)
        $counts = ['tp' => 0, 'fp' => 0, 'fn' => 0, 'tn' => 0];
        foreach ($sampleIds as $id) {
            if (($reference[$id] ?? null) === null) {
                continue;
            }
            $row = $rows[$id] ?? null;
            $ai = $row === null || $row->status === null ? true : (bool) $row->status;
            $counts[$reference[$id] ? ($ai ? 'tp' : 'fn') : ($ai ? 'fp' : 'tn')]++;
        }
        $config['counts'] = $counts;
        $config['metrics'] = self::metrics($counts);
        $config['ci'] = $this->bootstrap($counts, $seed + $screening->id);

        if (!$complete) {
            $config['seal'] = 'waiting_reference';
        } elseif ($included < $settings['min_included']) {
            $config['seal'] = 'insufficient';
            $config['reasons'][] = $included . ' included studies in the sample, fewer than ' . $settings['min_included'];
        } else {
            [$config['seal'], $config['reasons']] = self::seal($config['metrics'], $config['ci'], $settings);
        }

        return $config;
    }

    /**
     * Seal of a configuration with enough included studies in the sample.
     *
     * @return array{0: string, 1: array<int, string>}
     */
    public static function seal(array $metrics, ?array $ci, array $settings): array
    {
        $reasons = [];
        $checks = ['recall' => 'Recall', 'kappa' => 'Kappa'];
        foreach ($checks as $key => $label) {
            $value = $metrics[$key];
            if ($value === null || $value < $settings[$key]) {
                $reasons[] = $label . ' ' . self::fmt($value) . ' below ' . self::fmt($settings[$key]);
            } elseif (!empty($settings['require_ci']) && ($ci[$key]['low'] ?? null) !== null && $ci[$key]['low'] < $settings[$key]) {
                $reasons[] = $label . ' 95% interval lower bound ' . self::fmt($ci[$key]['low']) . ' below ' . self::fmt($settings[$key]);
            }
        }
        if ($reasons) {
            return ['rejected', $reasons];
        }
        foreach ($checks as $key => $label) {
            if ($metrics[$key] - $settings[$key] < $settings['margin']) {
                $reasons[] = $label . ' ' . self::fmt($metrics[$key]) . ' less than ' . self::fmt($settings['margin']) . ' above ' . self::fmt($settings[$key]);
            }
        }

        return [$reasons ? 'borderline' : 'approved', $reasons];
    }

    /**
     * Recall, precision, Cohen's kappa and accuracy of the AI (positive = included) against the reference.
     */
    public static function metrics(array $c): array
    {
        $n = $c['tp'] + $c['fp'] + $c['fn'] + $c['tn'];
        $recall = $c['tp'] + $c['fn'] > 0 ? $c['tp'] / ($c['tp'] + $c['fn']) : null;
        $precision = $c['tp'] + $c['fp'] > 0 ? $c['tp'] / ($c['tp'] + $c['fp']) : null;
        $accuracy = $n > 0 ? ($c['tp'] + $c['tn']) / $n : null;

        return [
            'recall' => $recall,
            'precision' => $precision,
            'kappa' => self::kappa($c['tp'], $c['fp'], $c['fn'], $c['tn']),
            'accuracy' => $accuracy,
        ];
    }

    /**
     * Cohen's kappa of a 2x2 table (a = both include, b = first excludes / second includes, ...).
     */
    public static function kappa(int $tp, int $fp, int $fn, int $tn): ?float
    {
        $n = $tp + $fp + $fn + $tn;
        if ($n === 0) {
            return null;
        }
        $po = ($tp + $tn) / $n;
        $pe = (($tp + $fp) * ($tp + $fn) + ($fn + $tn) * ($fp + $tn)) / ($n * $n);
        if (abs(1 - $pe) < 1e-12) {
            return $po >= 1 - 1e-12 ? 1.0 : 0.0;
        }

        return ($po - $pe) / (1 - $pe);
    }

    /**
     * 95% percentile bootstrap intervals of the metrics. Resampling the studies only depends on the
     * counts of the 2x2 table, so the result is cached by counts and seed.
     */
    public function bootstrap(array $counts, int $seed): array
    {
        $key = 'calibration-bootstrap:' . md5(json_encode([$counts, $seed, self::BOOTSTRAP_RESAMPLES]));

        return Cache::remember($key, now()->addDay(), function () use ($counts, $seed) {
            $n = array_sum($counts);
            $bounds = [$counts['tp'], $counts['tp'] + $counts['fp'], $counts['tp'] + $counts['fp'] + $counts['fn']];
            $rng = new Randomizer(new Mt19937($seed));
            $values = ['recall' => [], 'precision' => [], 'kappa' => [], 'accuracy' => []];

            for ($b = 0; $b < self::BOOTSTRAP_RESAMPLES && $n > 0; $b++) {
                $c = ['tp' => 0, 'fp' => 0, 'fn' => 0, 'tn' => 0];
                for ($i = 0; $i < $n; $i++) {
                    $r = $rng->getInt(0, $n - 1);
                    $c[$r < $bounds[0] ? 'tp' : ($r < $bounds[1] ? 'fp' : ($r < $bounds[2] ? 'fn' : 'tn'))]++;
                }
                foreach (self::metrics($c) as $metric => $value) {
                    if ($value !== null) {
                        $values[$metric][] = $value;
                    }
                }
            }

            $out = [];
            foreach ($values as $metric => $list) {
                sort($list);
                $out[$metric] = $list
                    ? ['low' => self::percentile($list, 0.025), 'high' => self::percentile($list, 0.975)]
                    : ['low' => null, 'high' => null];
            }

            return $out;
        });
    }

    private static function percentile(array $sorted, float $p): float
    {
        $index = ($p * (count($sorted) - 1));
        $lower = (int) floor($index);
        $upper = (int) ceil($index);

        return $sorted[$lower] + ($sorted[$upper] - $sorted[$lower]) * ($index - $lower);
    }

    /**
     * Sample studies and those where the two human screenings diverge (study table highlights).
     *
     * @return array{sample: array<int, true>, divergent: array<int, true>}
     */
    public function studyFlags(InitialCalibration $calibration): array
    {
        $sampleIds = $this->sampleIds($calibration);
        $humans = $calibration->screenings()->where('scope', 'sample')->where('tipo', 'Human')->orderBy('id')->get();

        return [
            'sample' => array_fill_keys($sampleIds, true),
            'divergent' => array_fill_keys($this->humanAgreement($humans, $sampleIds)['divergent_ids'], true),
        ];
    }

    /**
     * Agreement between the first two human screenings of the sample, and the studies where they diverge.
     */
    private function humanAgreement($humans, array $sampleIds): array
    {
        $list = $humans->map(fn (InitialScreening $s) => [
            'id' => $s->id,
            'name' => $s->nome,
            'responsible' => $s->responsavel?->name,
            'decided' => DB::table('initial_screening_study')->where('initial_screening_id', $s->id)
                ->whereIn('study_id', $sampleIds)->whereNotNull('status')->count(),
        ])->all();

        $result = ['screenings' => $list, 'kappa' => null, 'compared' => 0, 'divergent' => 0, 'divergent_ids' => []];
        if (count($list) < 2) {
            return $result;
        }

        $statuses = [];
        foreach ([$list[0]['id'], $list[1]['id']] as $k => $screeningId) {
            $statuses[$k] = DB::table('initial_screening_study')->where('initial_screening_id', $screeningId)
                ->whereIn('study_id', $sampleIds)->whereNotNull('status')->pluck('status', 'study_id')->all();
        }
        $c = ['tp' => 0, 'fp' => 0, 'fn' => 0, 'tn' => 0];
        foreach ($statuses[0] as $studyId => $a) {
            if (!array_key_exists($studyId, $statuses[1])) {
                continue;
            }
            $a = (bool) $a;
            $b = (bool) $statuses[1][$studyId];
            $c[$a ? ($b ? 'tp' : 'fn') : ($b ? 'fp' : 'tn')]++;
            if ($a !== $b) {
                $result['divergent_ids'][] = (int) $studyId;
            }
        }
        $result['compared'] = array_sum($c);
        $result['divergent'] = count($result['divergent_ids']);
        $result['kappa'] = self::kappa($c['tp'], $c['fp'], $c['fn'], $c['tn']);

        return $result;
    }

    /**
     * Run an approved configuration (borderline ones only with confirmation) over the studies out of
     * the sample, once or (temperature above zero) two or three times.
     *
     * @return InitialScreening[] the new screenings
     */
    public function apply(InitialCalibration $calibration, int $screeningId, User $user, bool $confirmBorderline, int $runs): array
    {
        $evaluation = $this->evaluate($calibration);
        $config = collect($evaluation['configs'])->firstWhere('id', $screeningId);
        if (!$config) {
            throw new \RuntimeException('This screening is not an AI configuration of the calibration sample.');
        }
        if ($config['seal'] === 'borderline' && !$confirmBorderline) {
            throw new \RuntimeException('This configuration is borderline: confirm to apply it to the rest.');
        }
        if (!in_array($config['seal'], ['approved', 'borderline'], true)) {
            throw new \RuntimeException('Only an approved configuration can be applied to the rest (seal: ' . self::SEALS[$config['seal']] . ').');
        }
        $source = InitialScreening::findOrFail($screeningId);
        $runs = max(1, min(3, $runs));
        if ($runs > 1 && !($source->temperature > 0)) {
            throw new \RuntimeException('Repeated runs only make sense with a temperature above zero.');
        }

        $created = DB::transaction(function () use ($calibration, $source, $user, $config, $evaluation, $runs) {
            $created = [];
            for ($run = 1; $run <= $runs; $run++) {
                $created[] = InitialScreening::create([
                    'project_id' => $source->project_id,
                    'nome' => $source->nome . ' (rest' . ($runs > 1 ? ', run ' . $run : '') . ')',
                    'tipo' => $source->tipo,
                    'ai_model_id' => $source->ai_model_id,
                    'template_id' => $source->template_id,
                    'temperature' => $source->temperature,
                    'reasoning_effort' => $source->reasoning_effort,
                    // The source's responsible: the API key (or Ollama URL) the job uses is theirs
                    'responsavel_id' => $source->responsavel_id,
                    'data' => now()->toDateString(),
                    'scope' => 'rest',
                    'initial_calibration_id' => $calibration->id,
                ]);
            }

            $calibration->update([
                'approved_screening_id' => $source->id,
                'approved_by' => $user->id,
                'approved_at' => now(),
                'approval' => [
                    'screening_name' => $source->nome,
                    'model' => $config['model'],
                    'template' => $config['template'],
                    'temperature' => $config['temperature'],
                    'reasoning_effort' => $config['reasoning_effort'],
                    'seal' => $config['seal'],
                    'reasons' => $config['reasons'],
                    'confirmed_borderline' => $config['seal'] === 'borderline',
                    'metrics' => $config['metrics'],
                    'ci' => $config['ci'],
                    'counts' => $config['counts'] ?? null,
                    'unparsed' => $config['unparsed'],
                    'cost' => $config['cost'],
                    'thresholds' => $evaluation['settings'],
                    'sample_size' => $evaluation['sample_size'],
                    'reference' => $evaluation['reference'],
                    'human_kappa' => $evaluation['humans']['kappa'],
                    'human_divergent' => $evaluation['humans']['divergent'],
                    'configs_tested' => array_map(fn ($c) => [
                        'id' => $c['id'], 'name' => $c['name'], 'model' => $c['model'], 'template' => $c['template'],
                        'temperature' => $c['temperature'], 'reasoning_effort' => $c['reasoning_effort'], 'seal' => $c['seal'], 'metrics' => $c['metrics'],
                        'ci' => $c['ci'], 'unparsed' => $c['unparsed'], 'cost' => $c['cost'],
                    ], $evaluation['configs']),
                    'runs' => $runs,
                    'rest_screening_ids' => array_map(fn ($s) => $s->id, $created),
                ],
                // A new application invalidates the previous consolidation summary (decisions stay)
                'consolidation' => null,
                'consolidated_at' => null,
                'consolidated_by' => null,
            ]);

            return $created;
        });

        foreach ($created as $screening) {
            if ($screening->tipo === 'AI OpenRouter') {
                \App\Jobs\ProcessOpenRouter::dispatch($screening);
            } else {
                \App\Jobs\ProcessOllama::dispatch($screening);
            }
        }

        return $created;
    }

    /**
     * Record the AI decisions on the rest of the studies. Never overwrites a decision a person gave;
     * doubtful cases are left N/A and flagged for human review.
     */
    public function consolidate(InitialCalibration $calibration, User $user): array
    {
        $runIds = $calibration->approval['rest_screening_ids'] ?? [];
        $runs = InitialScreening::whereIn('id', $runIds)->where('initial_calibration_id', $calibration->id)->orderBy('id')->get();
        if ($runs->isEmpty()) {
            throw new \RuntimeException('Apply an approved configuration to the rest before consolidating.');
        }
        $project = $calibration->project;
        $first = $runs->first();
        $studies = $first->scopedStudies()->get(['id', 'status_selecao_inicial', 'origem_selecao_inicial', 'comentario_selecao_inicial']);

        $rows = [];
        foreach ($runs as $run) {
            $rows[$run->id] = DB::table('initial_screening_study')->where('initial_screening_id', $run->id)
                ->get(['study_id', 'status', 'output_ai'])->keyBy('study_id');
        }

        $summary = ['included' => 0, 'excluded' => 0, 'review' => 0, 'review_reasons' => array_fill_keys(array_keys(self::REVIEW_REASONS), 0),
            'kept_human' => 0, 'pending' => 0, 'total' => $studies->count(), 'runs' => $runs->count(),
            'screenings' => $runs->map(fn ($r) => ['id' => $r->id, 'name' => $r->nome])->all()];
        $date = now()->toDateString();
        $names = $runs->pluck('nome')->map(fn ($n) => '"' . $n . '"')->implode(', ');

        DB::transaction(function () use ($studies, $runs, $rows, $project, $first, $calibration, &$summary, $date, $names) {
            foreach ($studies as $study) {
                $origin = $study->origem_selecao_inicial;
                $isHuman = in_array($origin, ['human', 'reviewed', 'na_bulk'], true)
                    || ($origin === null && $study->status_selecao_inicial !== null);
                if ($isHuman) {
                    $summary['kept_human']++;
                    continue;
                }

                $results = [];
                foreach ($runs as $run) {
                    $row = $rows[$run->id][$study->id] ?? null;
                    if ($row === null || ($row->status === null && $row->output_ai === null)) {
                        $results = null;
                        break;
                    }
                    $results[] = $row;
                }
                if ($results === null) {
                    $summary['pending']++;
                    continue;
                }

                $statuses = array_map(fn ($r) => $r->status === null ? null : (bool) $r->status, $results);
                $reason = null;
                if (count(array_unique(array_map('json_encode', $statuses))) > 1) {
                    $reason = 'disagreement';
                } elseif ($statuses[0] === null) {
                    $reason = 'unparsed';
                } elseif ($statuses[0] === false) {
                    foreach ($results as $r) {
                        if (!$this->criteria->isFirmExclusion($project->id, $r->output_ai)) {
                            $reason = 'weak_exclusion';
                            break;
                        }
                    }
                }

                if ($reason !== null) {
                    $status = null;
                    $newOrigin = 'review';
                    $comment = 'Flagged for human review by the sample calibration #' . $calibration->id . ' (' . $names . '): '
                        . self::REVIEW_REASONS[$reason] . '. ' . $date;
                    $summary['review']++;
                    $summary['review_reasons'][$reason]++;
                } else {
                    $status = $statuses[0];
                    $newOrigin = 'ai';
                    $comment = ($status ? 'Included' : 'Excluded') . ' by the AI screening ' . $names
                        . ' after the sample calibration #' . $calibration->id . '. ' . $date;
                    $summary[$status ? 'included' : 'excluded']++;
                }

                // Keep a note a person wrote on a study without a decision
                $previous = (string) $study->comentario_selecao_inicial;
                if ($origin === null && trim($previous) !== '') {
                    $comment .= "\n" . $previous;
                }

                SyncWrites::update(DB::table('studies')->where('id', $study->id), [
                    'status_selecao_inicial' => $status,
                    'origem_selecao_inicial' => $newOrigin,
                    'comentario_selecao_inicial' => $comment,
                    'updated_at' => now(),
                ]);
                $this->copyCriteria($study->id, $first->id, $status);
            }
        });

        $calibration->update([
            'consolidated_by' => $user->id,
            'consolidated_at' => now(),
            'consolidation' => $summary,
        ]);

        return $summary;
    }

    /**
     * The study's own initial selection criteria become those the AI recorded in the (first) run.
     */
    private function copyCriteria(int $studyId, int $screeningId, ?bool $status): void
    {
        SyncWrites::delete(DB::table('study_inclusion_criteria')->where('study_id', $studyId)->where('type', 'initial'));
        SyncWrites::delete(DB::table('study_exclusion_criteria')->where('study_id', $studyId)->where('type', 'initial'));
        if ($status === null) {
            return;
        }
        $type = $status ? 'inclusion' : 'exclusion';
        $now = now();
        $ids = DB::table("study_{$type}_criteria_screening")->where('study_id', $studyId)
            ->where('initial_screening_id', $screeningId)->pluck("{$type}_criteria_id")->unique();
        if ($ids->isNotEmpty()) {
            SyncWrites::insert("study_{$type}_criteria", $ids->map(fn ($id) => [
                'study_id' => $studyId,
                "{$type}_criteria_id" => $id,
                'type' => 'initial',
                'created_at' => $now,
                'updated_at' => $now,
            ])->all());
        }
    }

    /** Studies the calibration flagged for human review that still have no decision. */
    public function pendingReviewCount(Project $project): int
    {
        return Study::where('project_id', $project->id)
            ->where('status_duplicados_exclusao', 1)
            ->where('origem_selecao_inicial', 'review')
            ->whereNull('status_selecao_inicial')
            ->count();
    }

    /**
     * Label of who decided a study's initial selection (Excel export, study table).
     */
    public static function originLabel(?string $origin, $status): string
    {
        if ($origin !== null && isset(self::ORIGINS[$origin])) {
            return self::ORIGINS[$origin];
        }

        return $status === null ? '' : self::ORIGINS['human'];
    }

    /**
     * Summary of the calibration for the report and the PRISMA checklist; null when there is none.
     */
    public function report(Project $project): ?array
    {
        $calibration = $project->initialCalibration()->first();
        if (!$calibration) {
            return null;
        }
        $evaluation = $this->evaluate($calibration);
        $origins = Study::where('project_id', $project->id)->where('status_duplicados_exclusao', 1)
            ->selectRaw('origem_selecao_inicial AS origin, status_selecao_inicial AS status, COUNT(*) AS total')
            ->groupBy('origem_selecao_inicial', 'status_selecao_inicial')->get();
        $paths = ['human' => 0, 'ai_included' => 0, 'ai_excluded' => 0, 'review_pending' => 0, 'reviewed' => 0, 'na_bulk' => 0, 'undecided' => 0];
        foreach ($origins as $o) {
            $status = $o->status === null ? null : (bool) $o->status;
            $key = match (true) {
                $o->origin === 'ai' => $status ? 'ai_included' : 'ai_excluded',
                $o->origin === 'review' && $status === null => 'review_pending',
                $o->origin === 'reviewed' => 'reviewed',
                $o->origin === 'na_bulk' => 'na_bulk',
                $status === null => 'undecided',
                default => 'human',
            };
            $paths[$key] += (int) $o->total;
        }

        return [
            'id' => $calibration->id,
            'fraction' => $calibration->sample_fraction,
            'seed' => $calibration->seed,
            'eligible' => count($this->eligibleIds($project)),
            'sample_size' => $evaluation['sample_size'],
            'reference' => $evaluation['reference'],
            'humans' => $evaluation['humans'],
            'configs' => $evaluation['configs'],
            'settings' => $evaluation['settings'],
            'approval' => $calibration->approval,
            'approved_by' => $calibration->approver?->name,
            'approved_at' => $calibration->approved_at?->format('Y-m-d'),
            'consolidation' => $calibration->consolidation,
            'consolidated_at' => $calibration->consolidated_at?->format('Y-m-d'),
            'paths' => $paths,
        ];
    }

    public static function fmt(?float $value, int $decimals = 3): string
    {
        return $value === null ? 'n/a' : number_format($value, $decimals);
    }
}

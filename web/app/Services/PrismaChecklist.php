<?php

namespace App\Services;

use App\Models\Project;
use Illuminate\Support\Facades\DB;

/**
 * PRISMA 2020 checklist (Page MJ, et al. BMJ 2021;372:n71, CC BY 4.0), with suggestions drawn
 * from what the project recorded in the tool (protocol, search strings, screenings, extractions,
 * flow numbers) for the items it can document.
 */
class PrismaChecklist
{
    public const STATUSES = [
        'reported' => 'Reported',
        'not_applicable' => 'Not applicable',
        'not_reported' => 'Not reported yet',
    ];

    /** [id, section, topic, item text]; a topic is shown on its first item only. */
    public const ITEMS = [
        ['1', 'TITLE', 'Title', 'Identify the report as a systematic review.'],
        ['2', 'ABSTRACT', 'Abstract', 'See the PRISMA 2020 for Abstracts checklist.'],
        ['3', 'INTRODUCTION', 'Rationale', 'Describe the rationale for the review in the context of existing knowledge.'],
        ['4', 'INTRODUCTION', 'Objectives', 'Provide an explicit statement of the objective(s) or question(s) the review addresses.'],
        ['5', 'METHODS', 'Eligibility criteria', 'Specify the inclusion and exclusion criteria for the review and how studies were grouped for the syntheses.'],
        ['6', 'METHODS', 'Information sources', 'Specify all databases, registers, websites, organisations, reference lists and other sources searched or consulted to identify studies. Specify the date when each source was last searched or consulted.'],
        ['7', 'METHODS', 'Search strategy', 'Present the full search strategies for all databases, registers and websites, including any filters and limits used.'],
        ['8', 'METHODS', 'Selection process', 'Specify the methods used to decide whether a study met the inclusion criteria of the review, including how many reviewers screened each record and each report retrieved, whether they worked independently, and if applicable, details of automation tools used in the process.'],
        ['9', 'METHODS', 'Data collection process', 'Specify the methods used to collect data from reports, including how many reviewers collected data from each report, whether they worked independently, any processes for obtaining or confirming data from study investigators, and if applicable, details of automation tools used in the process.'],
        ['10a', 'METHODS', 'Data items', 'List and define all outcomes for which data were sought. Specify whether all results that were compatible with each outcome domain in each study were sought (e.g. for all measures, time points, analyses), and if not, the methods used to decide which results to collect.'],
        ['10b', 'METHODS', 'Data items', 'List and define all other variables for which data were sought (e.g. participant and intervention characteristics, funding sources). Describe any assumptions made about any missing or unclear information.'],
        ['11', 'METHODS', 'Study risk of bias assessment', 'Specify the methods used to assess risk of bias in the included studies, including details of the tool(s) used, how many reviewers assessed each study and whether they worked independently, and if applicable, details of automation tools used in the process.'],
        ['12', 'METHODS', 'Effect measures', 'Specify for each outcome the effect measure(s) (e.g. risk ratio, mean difference) used in the synthesis or presentation of results.'],
        ['13a', 'METHODS', 'Synthesis methods', 'Describe the processes used to decide which studies were eligible for each synthesis (e.g. tabulating the study intervention characteristics and comparing against the planned groups for each synthesis (item #5)).'],
        ['13b', 'METHODS', 'Synthesis methods', 'Describe any methods required to prepare the data for presentation or synthesis, such as handling of missing summary statistics, or data conversions.'],
        ['13c', 'METHODS', 'Synthesis methods', 'Describe any methods used to tabulate or visually display results of individual studies and syntheses.'],
        ['13d', 'METHODS', 'Synthesis methods', 'Describe any methods used to synthesize results and provide a rationale for the choice(s). If meta-analysis was performed, describe the model(s), method(s) to identify the presence and extent of statistical heterogeneity, and software package(s) used.'],
        ['13e', 'METHODS', 'Synthesis methods', 'Describe any methods used to explore possible causes of heterogeneity among study results (e.g. subgroup analysis, meta-regression).'],
        ['13f', 'METHODS', 'Synthesis methods', 'Describe any sensitivity analyses conducted to assess robustness of the synthesized results.'],
        ['14', 'METHODS', 'Reporting bias assessment', 'Describe any methods used to assess risk of bias due to missing results in a synthesis (arising from reporting biases).'],
        ['15', 'METHODS', 'Certainty assessment', 'Describe any methods used to assess certainty (or confidence) in the body of evidence for an outcome.'],
        ['16a', 'RESULTS', 'Study selection', 'Describe the results of the search and selection process, from the number of records identified in the search to the number of studies included in the review, ideally using a flow diagram.'],
        ['16b', 'RESULTS', 'Study selection', 'Cite studies that might appear to meet the inclusion criteria, but which were excluded, and explain why they were excluded.'],
        ['17', 'RESULTS', 'Study characteristics', 'Cite each included study and present its characteristics.'],
        ['18', 'RESULTS', 'Risk of bias in studies', 'Present assessments of risk of bias for each included study.'],
        ['19', 'RESULTS', 'Results of individual studies', 'For all outcomes, present, for each study: (a) summary statistics for each group (where appropriate) and (b) an effect estimate and its precision (e.g. confidence/credible interval), ideally using structured tables or plots.'],
        ['20a', 'RESULTS', 'Results of syntheses', 'For each synthesis, briefly summarise the characteristics and risk of bias among contributing studies.'],
        ['20b', 'RESULTS', 'Results of syntheses', 'Present results of all statistical syntheses conducted. If meta-analysis was done, present for each the summary estimate and its precision (e.g. confidence/credible interval) and measures of statistical heterogeneity. If comparing groups, describe the direction of the effect.'],
        ['20c', 'RESULTS', 'Results of syntheses', 'Present results of all investigations of possible causes of heterogeneity among study results.'],
        ['20d', 'RESULTS', 'Results of syntheses', 'Present results of all sensitivity analyses conducted to assess the robustness of the synthesized results.'],
        ['21', 'RESULTS', 'Reporting biases', 'Present assessments of risk of bias due to missing results (arising from reporting biases) for each synthesis assessed.'],
        ['22', 'RESULTS', 'Certainty of evidence', 'Present assessments of certainty (or confidence) in the body of evidence for each outcome assessed.'],
        ['23a', 'DISCUSSION', 'Discussion', 'Provide a general interpretation of the results in the context of other evidence.'],
        ['23b', 'DISCUSSION', 'Discussion', 'Discuss any limitations of the evidence included in the review.'],
        ['23c', 'DISCUSSION', 'Discussion', 'Discuss any limitations of the review processes used.'],
        ['23d', 'DISCUSSION', 'Discussion', 'Discuss implications of the results for practice, policy, and future research.'],
        ['24a', 'OTHER INFORMATION', 'Registration and protocol', 'Provide registration information for the review, including register name and registration number, or state that the review was not registered.'],
        ['24b', 'OTHER INFORMATION', 'Registration and protocol', 'Indicate where the review protocol can be accessed, or state that a protocol was not prepared.'],
        ['24c', 'OTHER INFORMATION', 'Registration and protocol', 'Describe and explain any amendments to information provided at registration or in the protocol.'],
        ['25', 'OTHER INFORMATION', 'Support', 'Describe sources of financial or non-financial support for the review, and the role of the funders or sponsors in the review.'],
        ['26', 'OTHER INFORMATION', 'Competing interests', 'Declare any competing interests of review authors.'],
        ['27', 'OTHER INFORMATION', 'Availability of data, code and other materials', 'Report which of the following are publicly available and where they can be found: template data collection forms; data extracted from included studies; data used for all analyses; analytic code; any other materials used in the review.'],
    ];

    public static function itemIds(): array
    {
        return array_column(self::ITEMS, 0);
    }

    /**
     * The checklist rows with the project's answers.
     *
     * @return array<int, array{id: string, section: string, topic: string, text: string, show_topic: bool,
     *               status: string, location: string, notes: string, suggestion: ?string}>
     */
    public function rows(Project $project, array $flow): array
    {
        $answers = $project->prisma_checklist ?? [];
        $suggestions = $this->suggestions($project, $flow);

        $rows = [];
        $previousTopic = null;
        foreach (self::ITEMS as [$id, $section, $topic, $text]) {
            $answer = $answers[$id] ?? [];
            $rows[] = [
                'id' => $id,
                'section' => $section,
                'topic' => $topic,
                'text' => $text,
                'show_topic' => $topic !== $previousTopic,
                'status' => $answer['status'] ?? '',
                'location' => $answer['location'] ?? '',
                'notes' => $answer['notes'] ?? '',
                'suggestion' => $suggestions[$id] ?? null,
            ];
            $previousTopic = $topic;
        }

        return $rows;
    }

    /**
     * What the tool recorded for the items it can document, as plain text to adapt in the
     * manuscript.
     *
     * @return array<string, string>
     */
    public function suggestions(Project $project, array $flow): array
    {
        $project->loadMissing([
            'researchQuestions', 'inclusionCriterias', 'exclusionCriterias', 'searchStrings',
            'initialScreenings.aiModel', 'initialScreenings.responsavel',
            'finalScreenings.aiModel', 'finalScreenings.template', 'finalScreenings.responsavel',
            'extractions.aiModel', 'extractions.template', 'extractions.responsavel',
        ]);
        $s = [];

        // 4. Objectives
        $lines = [];
        if ($project->objetivo) {
            $lines[] = 'Objective: ' . trim($project->objetivo);
        }
        foreach ($project->researchQuestions as $i => $rq) {
            $lines[] = ($rq->custom_id ?: 'RQ' . ($i + 1)) . ': ' . trim($rq->research_question);
        }
        $frameworkText = app(QuestionFramework::class)->text($project);
        if ($frameworkText !== '') {
            $lines[] = $frameworkText;
        }
        if ($lines) {
            $s['4'] = implode("\n", $lines);
        }

        // 5. Eligibility criteria
        $lines = [];
        foreach ($project->inclusionCriterias as $c) {
            $lines[] = 'Inclusion ' . ($c->custom_id ? $c->custom_id . ': ' : '') . trim($c->inclusion_criteria);
        }
        foreach ($project->exclusionCriterias as $c) {
            $lines[] = 'Exclusion ' . ($c->custom_id ? $c->custom_id . ': ' : '') . trim($c->exclusion_criteria);
        }
        if ($project->research_time_interval) {
            $lines[] = 'Time interval: ' . $project->research_time_interval;
        }
        if ($project->type_of_publication) {
            $lines[] = 'Publication type: ' . $project->type_of_publication;
        }
        if ($project->area) {
            $lines[] = 'Area: ' . $project->area;
        }
        foreach (app(QuestionFramework::class)->filledElements($project) as $e) {
            if (empty($e['not_applicable']) && trim($e['description'] ?? '') !== '') {
                $lines[] = $e['label'] . ': ' . trim($e['description']);
            }
        }
        if ($lines) {
            $s['5'] = implode("\n", $lines);
        }

        // 6. Information sources, with the dates the records were imported
        if ($project->searchStrings->isNotEmpty()) {
            $dates = DB::table('studies')->where('project_id', $project->id)->whereNotNull('search_string_id')
                ->groupBy('search_string_id')
                ->get(['search_string_id', DB::raw('MIN(created_at) as first'), DB::raw('MAX(created_at) as last'), DB::raw('COUNT(*) as total')])
                ->keyBy('search_string_id');
            $lines = [];
            foreach ($project->searchStrings as $ss) {
                $d = $dates[$ss->id] ?? null;
                $lines[] = $ss->database
                    . ($ss->api_source ? ' (searched through its API)' : '')
                    . ($d ? ': ' . $d->total . ' records imported on ' . substr($d->last, 0, 10) : ': no records imported yet');
            }
            $lines[] = 'Note: the import date is when the records entered the tool; state the date each source was last searched.';
            $s['6'] = implode("\n", $lines);

            // 7. Search strategy
            $s['7'] = $project->searchStrings->map(fn ($ss) => $ss->database . ":\n" . trim($ss->string))->implode("\n\n");
        }

        // 8. Selection process, 9. Data collection process
        $describe = function ($runs, string $phase) {
            $lines = [];
            foreach ($runs as $run) {
                $who = $run->tipo === 'Human'
                    ? 'human reviewer' . ($run->responsavel ? ' (' . $run->responsavel->name . ')' : '')
                    : 'automation: large language model ' . ($run->aiModel?->name ?: 'not recorded') . ($run->tipo === 'AI Local' ? ' run locally (Ollama)' : ' via OpenRouter')
                        . ($run->template ? ', prompt template "' . $run->template->name . '"' : '')
                        . (!empty($run->reasoning_effort) ? ', reasoning effort ' . $run->reasoning_effort : '');
                $lines[] = $phase . ' "' . $run->nome . '"' . ($run->data ? ' (' . \Illuminate\Support\Carbon::parse($run->data)->format('Y-m-d') . ')' : '') . ': ' . $who;
            }

            return $lines;
        };
        $selection = array_merge(
            $describe($project->initialScreenings, 'Title and abstract screening'),
            $describe($project->finalScreenings, 'Full-text screening')
        );
        $selection = array_merge($selection, $this->calibrationLines($project));
        if ($selection) {
            $s['8'] = implode("\n", $selection);
        }
        $collection = $describe($project->extractions, 'Data extraction');
        if ($collection) {
            $s['9'] = implode("\n", $collection);
        }

        // 10a. Data items: the research questions the extraction answers
        if ($project->researchQuestions->isNotEmpty() && $project->extractions->isNotEmpty()) {
            $s['10a'] = "Data extracted to answer the research questions:\n"
                . $project->researchQuestions->map(fn ($rq, $i) => ($rq->custom_id ?: 'RQ' . ($i + 1)) . ': ' . trim($rq->research_question))->implode("\n");
        }

        // 11. Study risk of bias assessment, 18. Risk of bias in studies: the quality assessment phase
        $quality = app(QualityReport::class)->for($project);
        if ($quality['enabled'] && $quality['questions']) {
            $lines = ['Quality assessment of the included studies with ' . count($quality['questions']) . ' questions (maximum total score '
                . QualityReport::format($quality['max_total']) . '):'];
            foreach ($quality['questions'] as $q) {
                $lines[] = $q['custom_id'] . ($q['dimension'] ? ' [' . $q['dimension'] . ']' : '') . ': ' . $q['question']
                    . ' Scores: ' . implode('; ', array_map(fn ($o) => $o['label'] . ($o['description'] ? ' = ' . $o['description'] : ''), $q['options'])) . '.';
            }
            foreach ($quality['assessments'] as $a) {
                $lines[] = 'Quality assessment "' . $a['name'] . '"' . ($a['date'] ? ' (' . $a['date'] . ')' : '') . ': ' . $a['who'];
            }
            if (count($quality['assessments']) > 1) {
                $lines[] = 'State whether the assessments were done independently and how disagreements were resolved.';
            }
            $s['11'] = implode("\n", $lines);

            $results = [];
            foreach ($quality['assessments'] as $a) {
                $assessed = array_filter($a['studies'], fn ($st) => $st['assessed']);
                if (!$assessed) {
                    continue;
                }
                $results[] = 'Quality assessment "' . $a['name'] . '" (' . count($assessed) . ' of ' . count($a['studies']) . ' studies, maximum ' . QualityReport::format($quality['max_total']) . '):';
                foreach ($assessed as $st) {
                    $parts = [];
                    foreach ($quality['questions'] as $q) {
                        $parts[] = $q['custom_id'] . ' ' . QualityReport::format($st['scores'][$q['id']] ?? null);
                    }
                    $results[] = ($st['custom_id'] ?: '-') . ': ' . QualityReport::format($st['total']) . ' (' . implode(', ', $parts) . ')';
                }
            }
            if ($results) {
                $results[] = 'The scores per study can be downloaded from each assessment (Download Excel) on the Quality Assessment page.';
                $s['18'] = implode("\n", $results);
            }
        }

        // 16a / 16b. Study selection
        $n = $flow['numbers'];
        $lines = ['Records identified: ' . $flow['identified'] . ' ('
            . implode('; ', array_map(fn ($db) => $db['name'] . ' ' . $db['count'], $flow['databases'])) . ')'];
        $lines[] = 'Duplicates removed: ' . $n['duplicates'];
        $lines[] = 'Records screened: ' . $n['screened'] . '; excluded: ' . $n['screening_excluded'];
        $lines[] = 'Reports sought: ' . $n['sought'] . '; not retrieved: ' . $n['not_retrieved'];
        $lines[] = 'Reports assessed: ' . $n['assessed'] . '; excluded: ' . $n['assessed_excluded'];
        $lines[] = 'Studies included: ' . $n['included'];
        $lines[] = 'See the PRISMA 2020 flow diagram (PRISMA page of the project).';
        $s['16a'] = implode("\n", $lines);
        if (!empty($flow['reasons'])) {
            $s['16b'] = "Reasons for excluding reports:\n" . implode("\n", array_map(fn ($r) => $r['label'] . ': ' . $r['count'], $flow['reasons']));
        }

        // 17. Study characteristics
        if ($n['included'] > 0) {
            $s['17'] = $n['included'] . ' studies included. Their list (title, DOI, abstract, link) can be exported from the Final Selection page (Download XLS).';
        }

        return $s;
    }

    /**
     * Keep only known items and fields, trimmed.
     */
    public function sanitize(array $input): array
    {
        $clean = [];
        foreach (self::itemIds() as $id) {
            $answer = $input[$id] ?? null;
            if (!is_array($answer)) {
                continue;
            }
            $status = in_array($answer['status'] ?? '', array_keys(self::STATUSES), true) ? $answer['status'] : '';
            $location = mb_substr(trim((string) ($answer['location'] ?? '')), 0, 500);
            $notes = mb_substr(trim((string) ($answer['notes'] ?? '')), 0, 5000);
            if ($status !== '' || $location !== '' || $notes !== '') {
                $clean[$id] = ['status' => $status, 'location' => $location, 'notes' => $notes];
            }
        }

        return $clean;
    }

    /**
     * Item 8: how the sample calibration of the initial selection decided which AI screening
     * configuration screened the rest of the studies, and the human review of the doubtful cases.
     *
     * @return string[]
     */
    private function calibrationLines(Project $project): array
    {
        $r = app(SampleCalibration::class)->report($project);
        if (!$r) {
            return [];
        }
        $f = fn ($v) => SampleCalibration::fmt($v);
        $t = $r['settings'];
        $lines = [
            'Sample calibration of the AI screening (title and abstract): a random sample of ' . $r['sample_size'] . ' of ' . $r['eligible']
                . ' records (' . round($r['fraction'] * 100, 2) . '%, seed ' . $r['seed'] . ') was screened by people; the consolidated human decision was the reference ('
                . $r['reference']['included'] . ' included, ' . $r['reference']['excluded'] . ' excluded).',
            'An AI configuration could screen the remaining records only with recall >= ' . $f($t['recall']) . ' and Cohen\'s kappa >= ' . $f($t['kappa'])
                . ' against the reference, with at least ' . $t['min_included'] . ' included records in the sample; within ' . $f($t['margin'])
                . ' of a threshold the release needed explicit confirmation' . ($t['require_ci'] ? '; the lower bound of the 95% bootstrap interval also had to reach the thresholds' : '') . '.',
        ];
        if ($r['humans']['kappa'] !== null) {
            $lines[] = 'Agreement between the two human screenings of the sample: kappa ' . $f($r['humans']['kappa']) . ' (' . $r['humans']['divergent'] . ' of '
                . $r['humans']['compared'] . ' records diverged and were resolved in the study decision).';
        }
        $configs = $r['approval']['configs_tested'] ?? $r['configs'];
        foreach ($configs as $c) {
            if (!$c['metrics']) {
                continue;
            }
            $lines[] = 'Configuration "' . $c['name'] . '" (' . ($c['model'] ?: 'model not recorded') . ($c['template'] ? ', template "' . $c['template'] . '"' : '')
                . ', temperature ' . ($c['temperature'] ?? 'n/a') . (!empty($c['reasoning_effort']) ? ', reasoning effort ' . $c['reasoning_effort'] : '') . '): recall ' . $f($c['metrics']['recall'])
                . ' (95% CI ' . $f($c['ci']['recall']['low'] ?? null) . '-' . $f($c['ci']['recall']['high'] ?? null) . '), precision ' . $f($c['metrics']['precision'])
                . ', kappa ' . $f($c['metrics']['kappa']) . ' (95% CI ' . $f($c['ci']['kappa']['low'] ?? null) . '-' . $f($c['ci']['kappa']['high'] ?? null) . ')'
                . ', accuracy ' . $f($c['metrics']['accuracy']) . ($c['unparsed'] ? ', ' . $c['unparsed'] . ' responses not interpreted (counted as inclusions)' : '')
                . ': ' . strtolower(SampleCalibration::SEALS[$c['seal']]) . '.';
        }
        if ($r['approval']) {
            $a = $r['approval'];
            $lines[] = 'Configuration "' . $a['screening_name'] . '" was released for the remaining records' . ($r['approved_by'] ? ' by ' . $r['approved_by'] : '')
                . ($r['approved_at'] ? ' on ' . $r['approved_at'] : '') . (!empty($a['confirmed_borderline']) ? ' (borderline, confirmed explicitly)' : '')
                . (($a['runs'] ?? 1) > 1 ? ', run ' . $a['runs'] . ' times' : '') . '.';
        }
        if ($r['consolidation']) {
            $p = $r['paths'];
            $lines[] = 'AI decisions on the remaining records: ' . $p['ai_included'] . ' included, ' . $p['ai_excluded'] . ' excluded with a firm exclusion '
                . '(a criterion with an extreme score). Weak exclusions, responses not interpreted and disagreeing runs were sent to human review: '
                . $p['reviewed'] . ' reviewed, ' . $p['review_pending'] . ' still pending. ' . $p['human'] . ' records were decided by people'
                . ($p['na_bulk'] ? '; ' . $p['na_bulk'] . ' were included with "include all N/A"' : '') . '.';
        }
        $lines[] = 'Calibration workflow and default thresholds based on: ' . SampleCalibration::REFERENCE;

        return $lines;
    }
}

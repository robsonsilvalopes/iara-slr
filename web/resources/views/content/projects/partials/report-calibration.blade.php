{{--
    Sample calibration section of the project report (screen and print versions), after the
    initial selection. Needs $project; shown when the project has a calibration sample.
--}}
@php
    $cr = app(\App\Services\SampleCalibration::class)->report($project);
    $cf = fn ($v) => \App\Services\SampleCalibration::fmt($v);
    $cci = fn ($ci) => $ci && ($ci['low'] ?? null) !== null ? $cf($ci['low']) . ' - ' . $cf($ci['high']) : '-';
@endphp
@if($cr)
<div class="report-section">
    <h3>Sample Calibration of the Initial Selection</h3>

    <p>
        A random sample of <strong>{{ $cr['sample_size'] }}</strong> of {{ $cr['eligible'] }} studies
        ({{ round($cr['fraction'] * 100, 2) }}%, seed {{ $cr['seed'] }}) was screened by people. The consolidated human decision
        ({{ $cr['reference']['included'] }} included, {{ $cr['reference']['excluded'] }} excluded{{ $cr['reference']['complete'] ? '' : ', ' . ($cr['sample_size'] - $cr['reference']['decided']) . ' still without a decision' }})
        was the reference for the AI screening configurations.
    </p>
    <p>
        Thresholds: recall &ge; {{ $cf($cr['settings']['recall']) }}, Cohen's kappa &ge; {{ $cf($cr['settings']['kappa']) }},
        at least {{ $cr['settings']['min_included'] }} included studies in the sample, borderline margin {{ $cf($cr['settings']['margin']) }}{{ $cr['settings']['require_ci'] ? ', lower bound of the 95% interval also required' : '' }}.
        @if($cr['humans']['kappa'] !== null)
            Agreement between the two human screenings: kappa {{ $cf($cr['humans']['kappa']) }} ({{ $cr['humans']['divergent'] }} of {{ $cr['humans']['compared'] }} studies diverged).
        @endif
    </p>

    @if(count($cr['configs']) > 0)
    <h4>Configurations Tested on the Sample</h4>
    <table class="table table-bordered report-table">
        <thead>
            <tr>
                <th>Screening</th>
                <th>Model</th>
                <th>Template</th>
                <th>Temp.</th>
                <th>Reasoning</th>
                <th>Recall (95% CI)</th>
                <th>Precision (95% CI)</th>
                <th>Kappa (95% CI)</th>
                <th>Accuracy</th>
                <th>Not interpreted</th>
                <th>Cost (USD)</th>
                <th>Seal</th>
            </tr>
        </thead>
        <tbody>
            @foreach($cr['configs'] as $c)
            <tr>
                <td>{{ $c['name'] }}</td>
                <td>{{ $c['model'] ?? '-' }}</td>
                <td>{{ $c['template'] ?? '-' }}</td>
                <td>{{ $c['temperature'] ?? '-' }}</td>
                <td>{{ $c['reasoning_effort'] ?? '-' }}</td>
                <td>{{ $c['metrics'] ? $cf($c['metrics']['recall']) . ' (' . $cci($c['ci']['recall'] ?? null) . ')' : '-' }}</td>
                <td>{{ $c['metrics'] ? $cf($c['metrics']['precision']) . ' (' . $cci($c['ci']['precision'] ?? null) . ')' : '-' }}</td>
                <td>{{ $c['metrics'] ? $cf($c['metrics']['kappa']) . ' (' . $cci($c['ci']['kappa'] ?? null) . ')' : '-' }}</td>
                <td>{{ $c['metrics'] ? $cf($c['metrics']['accuracy']) : '-' }}</td>
                <td>{{ $c['unparsed'] }}</td>
                <td>{{ number_format($c['cost'], 4) }}</td>
                <td>{{ \App\Services\SampleCalibration::SEALS[$c['seal']] }}</td>
            </tr>
            @endforeach
        </tbody>
    </table>
    @endif

    @if($cr['approval'])
    <p>
        Configuration approved for the rest of the studies: <strong>{{ $cr['approval']['screening_name'] }}</strong>
        ({{ $cr['approval']['model'] ?? 'model not recorded' }}{{ !empty($cr['approval']['template']) ? ', template ' . $cr['approval']['template'] : '' }}),
        seal {{ strtolower(\App\Services\SampleCalibration::SEALS[$cr['approval']['seal']] ?? $cr['approval']['seal']) }}{{ !empty($cr['approval']['confirmed_borderline']) ? ' (confirmed explicitly)' : '' }},
        confirmed{{ $cr['approved_by'] ? ' by ' . $cr['approved_by'] : '' }}{{ $cr['approved_at'] ? ' on ' . $cr['approved_at'] : '' }}{{ ($cr['approval']['runs'] ?? 1) > 1 ? ', run ' . $cr['approval']['runs'] . ' times' : '' }}.
    </p>
    @else
    <p class="text-muted">No configuration was approved for the rest of the studies.</p>
    @endif

    <h4>Who Decided the Initial Selection</h4>
    <table class="table table-bordered report-table">
        <thead>
            <tr><th>Path</th><th>Studies</th></tr>
        </thead>
        <tbody>
            <tr><td>Decided by people</td><td>{{ $cr['paths']['human'] }}</td></tr>
            <tr><td>Included by the AI</td><td>{{ $cr['paths']['ai_included'] }}</td></tr>
            <tr><td>Excluded by the AI (firm exclusion)</td><td>{{ $cr['paths']['ai_excluded'] }}</td></tr>
            <tr><td>Flagged by the AI and reviewed by people</td><td>{{ $cr['paths']['reviewed'] }}</td></tr>
            <tr><td>Flagged by the AI, review pending</td><td>{{ $cr['paths']['review_pending'] }}</td></tr>
            @if($cr['paths']['na_bulk'])
            <tr><td>Included with "include all N/A"</td><td>{{ $cr['paths']['na_bulk'] }}</td></tr>
            @endif
            <tr><td>Without a decision</td><td>{{ $cr['paths']['undecided'] }}</td></tr>
        </tbody>
    </table>
    @if($cr['consolidation'])
    <p>Last consolidation{{ $cr['consolidated_at'] ? ' on ' . $cr['consolidated_at'] : '' }}: {{ $cr['consolidation']['included'] }} included, {{ $cr['consolidation']['excluded'] }} excluded,
        {{ $cr['consolidation']['review'] }} sent to human review, {{ $cr['consolidation']['kept_human'] }} human decisions kept.</p>
    @endif
</div>
@endif

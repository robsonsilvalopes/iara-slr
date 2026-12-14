{{--
    Quality assessment section of the project report (screen and print versions), after Data
    Extraction. Needs $project; shown only when the project uses the quality assessment phase.
--}}
@php
    $qr = app(\App\Services\QualityReport::class)->for($project);
    $qf = fn ($v) => \App\Services\QualityReport::format($v);
@endphp
@if($qr['enabled'])
<div class="report-section">
    <h3>Quality Assessment</h3>

    @if(count($qr['questions']) > 0)
    <h4>Quality Assessment Questions</h4>
    <table class="table table-bordered report-table">
        <thead>
            <tr>
                <th>Code</th>
                <th>Dimension</th>
                <th>Question</th>
                <th>Scores</th>
            </tr>
        </thead>
        <tbody>
            @foreach($qr['questions'] as $q)
            <tr>
                <td>{{ $q['custom_id'] }}</td>
                <td>{{ $q['dimension'] ?? '-' }}</td>
                <td>{{ $q['question'] }}</td>
                <td>
                    @foreach($q['options'] as $option)
                        <div><strong>{{ $option['label'] }}</strong>{{ $option['description'] ? ' - ' . $option['description'] : '' }}</div>
                    @endforeach
                </td>
            </tr>
            @endforeach
        </tbody>
    </table>
    <p>Maximum total score: {{ $qf($qr['max_total']) }}</p>
    @else
    <p class="text-muted">No quality assessment questions defined.</p>
    @endif

    @if(count($qr['assessments']) > 0)
    <h4>List of Quality Assessments</h4>
    <table class="table table-bordered report-table">
        <thead>
            <tr>
                <th>Name</th>
                <th>Type</th>
                <th>AI Model</th>
                <th>Template</th>
                <th>Responsible</th>
                <th>Date</th>
                <th>Studies assessed</th>
            </tr>
        </thead>
        <tbody>
            @foreach($qr['assessments'] as $assessment)
            <tr>
                <td>{{ $assessment['name'] }}</td>
                <td>{{ $assessment['type'] }}</td>
                <td>{{ $assessment['model'] ?? '-' }}</td>
                <td>{{ $assessment['template'] ?? '-' }}</td>
                <td>{{ $assessment['responsible'] ?? '-' }}</td>
                <td>{{ $assessment['date'] ?? '-' }}</td>
                <td>{{ $assessment['assessed'] }} / {{ count($assessment['studies']) }}</td>
            </tr>
            @endforeach
        </tbody>
    </table>

    <h4>Quality Scores of the Studies</h4>
    @foreach($qr['assessments'] as $assessment)
    <h5>{{ $assessment['name'] }}</h5>
    @if(count($assessment['studies']) > 0)
    <table class="table table-bordered report-table">
        <thead>
            <tr>
                <th>Study ID</th>
                <th>Study Title</th>
                @foreach($qr['questions'] as $q)
                    <th>{{ $q['custom_id'] }}</th>
                @endforeach
                <th>Total</th>
            </tr>
        </thead>
        <tbody>
            @foreach($assessment['studies'] as $study)
            <tr>
                <td>{{ $study['custom_id'] ?? 'N/A' }}</td>
                <td>{{ $study['name'] ?? 'N/A' }}</td>
                @foreach($qr['questions'] as $q)
                    <td>{{ $qf($study['scores'][$q['id']] ?? null) }}</td>
                @endforeach
                <td>{{ $study['assessed'] ? $qf($study['total']) . ' / ' . $qf($qr['max_total']) : '-' }}</td>
            </tr>
            @endforeach
        </tbody>
    </table>
    @else
    <p class="text-muted">No studies included in the final selection.</p>
    @endif
    @endforeach
    @else
    <p class="text-muted">No quality assessments yet.</p>
    @endif
</div>
@endif

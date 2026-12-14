@extends('layouts/contentNavbarLayout')

@section('title', $assessment->name . ' - Quality Assessment')

@section('content')
@php $isAi = $assessment->isAi(); $fmt = fn ($n) => rtrim(rtrim(number_format((float) $n, 2, '.', ''), '0'), '.'); @endphp
<div class="row mb-4">
    <div class="col-12">
        <div class="card">
            <div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                <h5 class="card-title mb-0">{{ $assessment->name }}</h5>
                <div class="d-flex flex-wrap gap-2">
                    <a href="{{ route('projects.quality', $project) }}" class="btn btn-sm btn-outline-secondary">
                        <i class="icon-base ri ri-arrow-left-line me-1"></i>Back
                    </a>
                    <a href="{{ route('quality-assessments.download', [$project, $assessment]) }}" class="btn btn-sm btn-success">
                        <i class="icon-base ri ri-file-excel-2-line me-1"></i>Download Excel
                    </a>
                    @if ($isAi)
                        <button type="button" class="btn btn-sm btn-primary" data-process="all">
                            <i class="icon-base ri ri-refresh-line me-1"></i>Reprocess
                        </button>
                        <button type="button" class="btn btn-sm btn-outline-primary" data-process="pending">
                            <i class="icon-base ri ri-refresh-line me-1"></i>Reprocess pending only
                        </button>
                    @endif
                </div>
            </div>
            <div class="card-body">
                <div class="row g-3">
                    <div class="col-md-3"><h6 class="text-muted mb-1">Type</h6><p class="mb-0">{{ $assessment->type }}</p></div>
                    <div class="col-md-3"><h6 class="text-muted mb-1">Date</h6><p class="mb-0">{{ $assessment->date?->format('Y-m-d') }}</p></div>
                    <div class="col-md-3"><h6 class="text-muted mb-1">Responsible</h6><p class="mb-0">{{ $assessment->responsible?->name }}</p></div>
                    <div class="col-md-3"><h6 class="text-muted mb-1">Maximum total score</h6><p class="mb-0">{{ $fmt($maxTotal) }} ({{ count($questions) }} questions)</p></div>
                    @if ($isAi)
                        <div class="col-md-3"><h6 class="text-muted mb-1">AI Model</h6><p class="mb-0">{{ $assessment->aiModel?->name ?? '-' }}</p></div>
                        <div class="col-md-3"><h6 class="text-muted mb-1">Template</h6><p class="mb-0">{{ $assessment->template?->name ?? '-' }}</p></div>
                        <div class="col-md-3"><h6 class="text-muted mb-1">Temperature</h6><p class="mb-0">{{ $assessment->temperature ?? 'Not recorded' }}</p></div>
                    @endif
                </div>
            </div>
        </div>
    </div>
</div>

@include('content.projects.partials.screening-status-chart', [
    'statusItems' => $statusItems,
    'chartTitle' => 'Assessment Progress',
    'chartScope' => 'in this assessment',
])

<div class="row">
    <div class="col-12">
        <div class="card">
            <div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                <h5 class="card-title mb-0">Studies</h5>
                <div class="d-flex flex-wrap gap-2">
                    <input type="search" id="qaSearch" class="form-control form-control-sm" style="width: 220px;" placeholder="Search ID or title">
                    <select id="qaStatusFilter" class="form-select form-select-sm" style="width: auto;" aria-label="Filter by status">
                        <option value="">All studies</option>
                        <option value="assessed">Assessed</option>
                        <option value="pending">Not assessed</option>
                    </select>
                </div>
            </div>
            <div class="card-body">
                @if (!count($questions))
                    <div class="alert alert-warning">This project has no quality questions. <a href="{{ route('projects.quality', $project) }}">Add them</a> first.</div>
                @endif
                <div class="table-responsive">
                    <table class="table table-hover">
                        <thead>
                            <tr>
                                <th style="width: 8%;">ID</th>
                                <th>Title</th>
                                @foreach ($questions as $q)
                                    <th class="text-center text-nowrap" title="{{ $q['question'] }}">{{ $q['custom_id'] }}</th>
                                @endforeach
                                <th class="text-center">Total</th>
                                <th style="width: 1%;">Actions</th>
                            </tr>
                        </thead>
                        <tbody id="qaStudiesBody"></tbody>
                    </table>
                </div>
            </div>
        </div>
    </div>
</div>

<!-- Study assessment modal -->
<div class="modal fade" id="qaStudyModal" tabindex="-1" aria-hidden="true">
    <div class="modal-dialog modal-xl modal-dialog-centered" role="document" style="max-width: 95vw;">
        <div class="modal-content" style="height: 90vh;">
            <div class="modal-header">
                <h5 class="modal-title" id="qaStudyModalTitle">Quality Assessment</h5>
                <button type="button" class="btn-close" data-bs-dismiss="modal" aria-label="Close"></button>
            </div>
            <div class="modal-body p-0" style="height: calc(90vh - 120px); overflow: hidden; display: flex; flex-direction: column;">
                <div class="row g-0 flex-grow-1" style="min-height: 0;">
                    <div class="col-md-8 border-end d-flex flex-column" style="overflow: hidden; min-height: 0;">
                        <ul class="nav nav-tabs px-3 pt-2" role="tablist">
                            <li class="nav-item" role="presentation">
                                <button class="nav-link active" data-bs-toggle="tab" data-bs-target="#quality-pdf-pane" type="button" role="tab">
                                    <i class="icon-base ri ri-file-pdf-line me-1"></i>PDF
                                </button>
                            </li>
                            <li class="nav-item" role="presentation">
                                <button class="nav-link" data-bs-toggle="tab" data-bs-target="#quality-md-pane" data-markdown-tab="quality" type="button" role="tab">
                                    <i class="icon-base ri ri-markdown-line me-1"></i>Article (Markdown)
                                </button>
                            </li>
                        </ul>
                        <div class="tab-content study-left-tabs p-0">
                            <div class="tab-pane fade show active" id="quality-pdf-pane" role="tabpanel">
                                <div id="qaPdfPreview" style="flex: 1; overflow: hidden; min-height: 0; display: flex; align-items: stretch; background-color: #f5f6f8;"></div>
                            </div>
                            <div class="tab-pane fade study-markdown-pane" id="quality-md-pane" role="tabpanel">
                                <div id="quality-md-content"></div>
                            </div>
                        </div>
                    </div>
                    <div class="col-md-4" style="height: 100%; overflow: auto;">
                        <div class="p-4">
                            <div id="qaStudyHeader" class="mb-3"></div>
                            <div id="qaQuestions"></div>
                            <div class="d-flex justify-content-between align-items-center border-top pt-3 mt-2">
                                <strong>Total</strong>
                                <span class="fs-5 fw-semibold" id="qaTotal"></span>
                            </div>
                            <div id="qaAiSection" class="d-none">
                                <hr class="my-4">
                                <details class="mb-2">
                                    <summary class="text-muted">AI Input (Prompt)</summary>
                                    <pre id="qaAiInput" class="mt-2 mb-0 small bg-light p-2 rounded" style="white-space: pre-wrap; max-height: 240px; overflow-y: auto;"></pre>
                                </details>
                                <details>
                                    <summary class="text-muted">AI Output (Response)</summary>
                                    <pre id="qaAiOutput" class="mt-2 mb-0 small bg-light p-2 rounded" style="white-space: pre-wrap; max-height: 240px; overflow-y: auto;"></pre>
                                </details>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
            <div class="modal-footer d-flex justify-content-between">
                <button type="button" class="btn btn-outline-secondary" id="qaPrev"><i class="icon-base ri ri-arrow-left-s-line"></i> Previous</button>
                <div class="d-flex gap-2">
                    <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Close</button>
                    <button type="button" class="btn btn-primary" id="qaSaveNext">Save &amp; Next <i class="icon-base ri ri-arrow-right-s-line"></i></button>
                    <button type="button" class="btn btn-outline-primary" id="qaNext">Next <i class="icon-base ri ri-arrow-right-s-line"></i></button>
                    <button type="button" class="btn btn-success" id="qaSave">Save</button>
                </div>
            </div>
        </div>
    </div>
</div>

@include('content.projects.partials.study-markdown-tab')
@include('content.projects.partials.extraction-evidence')
@include('content.projects.partials.project-steps-menu')
@endsection

@section('page-script')
<script>
document.addEventListener('DOMContentLoaded', function () {
    const saveBase = @json(url('/projects/' . $project->id . '/quality-assessments/' . $assessment->id));
    const questions = @json($questions);
    const studies = @json($studies);
    const isAi = @json($isAi);
    const maxTotal = @json((float) $maxTotal);
    const headers = {
        'Content-Type': 'application/json',
        'Accept': 'application/json',
        'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]').content,
        'X-Requested-With': 'XMLHttpRequest',
    };
    const esc = v => String(v ?? '').replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'}[c]));
    const notify = (message, type) => typeof window.showToast === 'function' ? window.showToast(message, type) : alert(message);
    const fmt = n => String(Math.round(Number(n) * 100) / 100);
    const scoreOf = (study, qid) => (study.scores[qid] || study.scores[String(qid)] || {});

    let visible = [];
    let current = -1;

    // ---------- Studies table ----------
    function renderTable() {
        const term = document.getElementById('qaSearch').value.trim().toLowerCase();
        const status = document.getElementById('qaStatusFilter').value;
        visible = studies.filter(s =>
            (!term || String(s.custom_id || '').toLowerCase().includes(term) || String(s.name || '').toLowerCase().includes(term)) &&
            (!status || (status === 'assessed') === s.assessed));
        const body = document.getElementById('qaStudiesBody');
        if (!visible.length) {
            body.innerHTML = '<tr><td colspan="' + (questions.length + 4) + '" class="text-muted">No studies.</td></tr>';
            return;
        }
        body.innerHTML = visible.map((s, i) =>
            '<tr>' +
            '<td class="text-nowrap">' + (s.assessed
                ? '<i class="icon-base ri ri-checkbox-circle-fill text-success me-2" title="Assessed"></i>'
                : '<i class="icon-base ri ri-checkbox-blank-circle-line text-muted me-2" title="Not assessed"></i>') + esc(s.custom_id || s.id) + '</td>' +
            '<td><a href="#" class="fw-semibold" data-open="' + i + '">' + esc(s.name || 'N/A') + '</a></td>' +
            questions.map(q => {
                const v = scoreOf(s, q.id).score;
                return '<td class="text-center">' + (v === null || v === undefined ? '<span class="text-muted">-</span>' : fmt(v)) + '</td>';
            }).join('') +
            '<td class="text-center fw-semibold">' + (s.assessed ? fmt(s.total) + ' / ' + fmt(maxTotal) : '<span class="text-muted">-</span>') + '</td>' +
            '<td><button type="button" class="btn btn-sm btn-label-primary text-nowrap" data-open="' + i + '"><i class="icon-base ri ri-edit-line me-1"></i>Assess</button></td>' +
            '</tr>'
        ).join('');
    }
    document.getElementById('qaSearch').addEventListener('input', renderTable);
    document.getElementById('qaStatusFilter').addEventListener('change', renderTable);
    document.getElementById('qaStudiesBody').addEventListener('click', function (e) {
        const open = e.target.closest('[data-open]');
        if (!open) return;
        e.preventDefault();
        openStudy(parseInt(open.dataset.open, 10));
        bootstrap.Modal.getOrCreateInstance(document.getElementById('qaStudyModal')).show();
    });

    // ---------- Study window ----------
    function evidenceFields(study) {
        const evidence = study.evidence || {};
        return questions.map((q, index) => ({
            id: q.id,
            label: q.custom_id,
            color: window.extractionEvidence.colorFor(index),
            quotes: evidence[q.id] || evidence[String(q.id)] || [],
        }));
    }

    function openStudy(index) {
        current = index;
        const study = visible[index];
        if (!study) return;
        document.getElementById('qaStudyModalTitle').textContent = 'Quality Assessment - ' + (study.custom_id || study.id);

        const pdf = document.getElementById('qaPdfPreview');
        pdf.innerHTML = study.pdf_path
            ? '<embed src="/storage/s3/' + encodeURIComponent(study.pdf_path) + '#toolbar=0&view=FitH" type="application/pdf" style="width: 100%; height: 100%; border: none; flex: 1; min-height: 0;" />'
            : '<div class="d-flex align-items-center justify-content-center h-100 w-100"><div class="text-center text-muted p-5"><i class="icon-base ri ri-file-pdf-line icon-3x mb-3"></i><p class="mb-0">No PDF available for this study</p></div></div>';

        window.studyMarkdownTab.show('quality', study, {
            afterRender: (article, shown) => window.extractionEvidence.highlight(article, evidenceFields(shown)),
        });

        document.getElementById('qaStudyHeader').innerHTML =
            '<span class="badge bg-label-primary mb-2">' + esc(study.custom_id || 'ID: ' + study.id) + '</span>' +
            '<h6 class="mb-0">' + esc(study.name || 'N/A') + '</h6>';

        const fields = evidenceFields(study);
        document.getElementById('qaQuestions').innerHTML = questions.map((q, qi) => {
            const saved = scoreOf(study, q.id);
            const quotes = fields[qi].quotes;
            return '<div class="mb-4" data-question="' + q.id + '">' +
                '<div class="d-flex align-items-center gap-2 mb-1">' +
                '<span class="evidence-swatch" style="--evidence-color: ' + fields[qi].color + '"></span>' +
                '<strong>' + esc(q.custom_id) + '</strong>' + (q.dimension ? '<span class="badge bg-label-secondary">' + esc(q.dimension) + '</span>' : '') +
                '</div>' +
                '<p class="mb-2">' + esc(q.question) + '</p>' +
                q.options.map((o, oi) => {
                    const id = 'qa-' + q.id + '-' + oi;
                    const checked = saved.score !== null && saved.score !== undefined && Math.abs(saved.score - o.score) < 0.0001;
                    return '<div class="form-check mb-1">' +
                        '<input class="form-check-input" type="radio" name="qa-' + q.id + '" id="' + id + '" value="' + o.score + '"' + (checked ? ' checked' : '') + '>' +
                        '<label class="form-check-label" for="' + id + '"><span class="badge bg-label-primary me-1">' + esc(o.label) + '</span>' + esc(o.description || '') + '</label></div>';
                }).join('') +
                '<button type="button" class="btn btn-link btn-sm px-0 qa-clear">Clear score</button>' +
                (quotes.length
                    ? '<details class="evidence-quotes mb-2"><summary class="text-muted">AI passages (' + quotes.length + ')</summary><ol class="ps-3 mb-0 mt-1">' +
                      quotes.map((quote, i) => '<li><a href="#" class="evidence-quote-link" data-evidence-field="' + q.id + '" data-evidence-quote="' + i + '">' + esc(quote) + '</a></li>').join('') +
                      '</ol></details>'
                    : '') +
                '<textarea class="form-control form-control-sm qa-justification" rows="2" placeholder="Justification">' + esc(saved.justification || '') + '</textarea>' +
                '</div>';
        }).join('') || '<div class="alert alert-info">No quality questions defined.</div>';

        const aiSection = document.getElementById('qaAiSection');
        aiSection.classList.toggle('d-none', !(isAi && (study.input_ai || study.output_ai)));
        document.getElementById('qaAiInput').textContent = study.input_ai || 'No AI input available';
        document.getElementById('qaAiOutput').textContent = study.output_ai || 'No AI output available';

        updateTotal();
        document.getElementById('qaPrev').disabled = current <= 0;
        document.getElementById('qaNext').disabled = current >= visible.length - 1;
        document.getElementById('qaSaveNext').disabled = current >= visible.length - 1;
    }

    function formScores() {
        return Array.from(document.querySelectorAll('#qaQuestions [data-question]')).map(block => {
            const checked = block.querySelector('input[type="radio"]:checked');
            return {
                question_id: parseInt(block.dataset.question, 10),
                score: checked ? parseFloat(checked.value) : null,
                justification: block.querySelector('.qa-justification').value.trim(),
            };
        });
    }

    function updateTotal() {
        const scores = formScores();
        const total = scores.reduce((sum, s) => sum + (s.score || 0), 0);
        const answered = scores.filter(s => s.score !== null).length;
        document.getElementById('qaTotal').textContent = fmt(total) + ' / ' + fmt(maxTotal) +
            (answered < questions.length ? ' (' + answered + ' of ' + questions.length + ' answered)' : '');
    }

    const panel = document.getElementById('qaQuestions');
    panel.addEventListener('change', updateTotal);
    panel.addEventListener('click', function (e) {
        const clear = e.target.closest('.qa-clear');
        if (clear) {
            clear.closest('[data-question]').querySelectorAll('input[type="radio"]').forEach(r => { r.checked = false; });
            updateTotal();
            return;
        }
        const link = e.target.closest('[data-evidence-field]');
        if (link) {
            e.preventDefault();
            window.studyMarkdownTab.open('quality').then(article => {
                if (!window.extractionEvidence.jump(article, link.dataset.evidenceField, link.dataset.evidenceQuote) && article) {
                    notify('This passage was not found in the article text.', 'warning');
                }
            });
        }
    });

    function save() {
        const study = visible[current];
        if (!study) return Promise.reject();
        const scores = formScores();
        return fetch(saveBase + '/studies/' + study.id + '/scores', {method: 'POST', headers, body: JSON.stringify({scores})})
            .then(r => r.json().catch(() => ({})).then(body => {
                if (!r.ok || !body.success) throw new Error(body.message || 'Could not save the scores.');
                return body;
            }))
            .then(body => {
                study.scores = {};
                scores.forEach(s => {
                    if (s.score !== null || s.justification) study.scores[s.question_id] = {score: s.score, justification: s.justification || null};
                });
                study.total = body.total;
                if (!isAi) study.assessed = Object.keys(study.scores).length > 0;
                renderTableKeepingOrder();
                notify(body.message, 'success');
            })
            .catch(err => { notify(err.message, 'error'); throw err; });
    }

    // Saving re-renders the table without changing the order the window navigates in
    function renderTableKeepingOrder() {
        const keep = visible;
        renderTable();
        visible = keep;
    }

    document.getElementById('qaSave').addEventListener('click', () => save().catch(() => {}));
    document.getElementById('qaSaveNext').addEventListener('click', () => save().then(() => openStudy(current + 1)).catch(() => {}));
    document.getElementById('qaNext').addEventListener('click', () => openStudy(current + 1));
    document.getElementById('qaPrev').addEventListener('click', () => openStudy(current - 1));
    document.getElementById('qaStudyModal').addEventListener('hidden.bs.modal', renderTable);

    // ---------- AI processing ----------
    document.querySelectorAll('[data-process]').forEach(btn => btn.addEventListener('click', function () {
        const pendingOnly = btn.dataset.process === 'pending';
        if (!confirm(pendingOnly
            ? 'Run the AI on the studies without a result?'
            : 'Run the AI again on every study? The current AI scores are replaced.')) return;
        btn.disabled = true;
        fetch(saveBase + '/process', {method: 'POST', headers, body: JSON.stringify({pending_only: pendingOnly})})
            .then(r => r.json().then(body => ({ok: r.ok, body})))
            .then(({ok, body}) => notify(body.message || (ok ? 'Processing started.' : 'Could not start the processing.'), ok ? 'success' : 'error'))
            .catch(() => notify('Could not start the processing.', 'error'))
            .finally(() => { btn.disabled = false; });
    }));

    renderTable();
});
</script>
@endsection

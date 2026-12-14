@extends('layouts/contentNavbarLayout')

@section('title', $project->name . ' - Quality Assessment')

@section('content')
<div class="row mb-4">
    <div class="col-12">
        <div class="card">
            <div class="card-body">
                <h2 class="card-title mb-1">{{ $project->name }}</h2>
                <div class="text-muted mb-3" style="font-size: 0.95rem;">Quality Assessment</div>
                <p class="text-muted small mb-3">
                    Define the questions used to assess the quality of the studies included in the final selection, each
                    with the scores it can get, then run one or more assessments: by a person, or by an AI model
                    (OpenRouter or local) with a quality assessment prompt template.
                </p>
                <a href="{{ route('projects.show', $project) }}" class="btn btn-label-secondary">
                    <i class="icon-base ri ri-arrow-left-line me-1"></i>Back
                </a>
            </div>
        </div>
    </div>
</div>

<!-- Quality questions -->
<div class="row mb-4">
    <div class="col-12">
        <div class="card">
            <div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                <h5 class="card-title mb-0"><i class="icon-base ri ri-questionnaire-line me-2"></i>Quality Questions</h5>
                <button type="button" class="btn btn-primary btn-sm" onclick="openQuestionModal()">
                    <i class="icon-base ri ri-add-line me-1"></i>Add Question
                </button>
            </div>
            <div class="card-body">
                <div class="table-responsive">
                    <table class="table table-hover align-top">
                        <thead>
                            <tr>
                                <th style="width: 8%;">Code</th>
                                <th style="width: 15%;">Dimension</th>
                                <th>Question</th>
                                <th style="width: 35%;">Scores</th>
                                <th style="width: 1%;">Actions</th>
                            </tr>
                        </thead>
                        <tbody id="questionsBody">
                            <tr><td colspan="5" class="text-muted">Loading...</td></tr>
                        </tbody>
                    </table>
                </div>
                <div class="text-muted small mt-2" id="questionsSummary"></div>
            </div>
        </div>
    </div>
</div>

<!-- Quality assessments -->
<div class="row mb-4">
    <div class="col-12">
        <div class="card">
            <div class="card-header d-flex flex-wrap justify-content-between align-items-center gap-2">
                <h5 class="card-title mb-0"><i class="icon-base ri ri-award-line me-2"></i>Assessments</h5>
                <button type="button" class="btn btn-primary btn-sm" onclick="openAssessmentModal()">
                    <i class="icon-base ri ri-add-line me-1"></i>Assessment
                </button>
            </div>
            <div class="card-body">
                <div class="table-responsive">
                    <table class="table table-hover">
                        <thead>
                            <tr>
                                <th>Name</th>
                                <th>Type</th>
                                <th>AI Model</th>
                                <th>Template</th>
                                <th>Responsible</th>
                                <th>Date</th>
                                <th>Progress</th>
                                <th style="width: 1%;">Actions</th>
                            </tr>
                        </thead>
                        <tbody id="assessmentsBody">
                            <tr><td colspan="8" class="text-muted">Loading...</td></tr>
                        </tbody>
                    </table>
                </div>
            </div>
        </div>
    </div>
</div>

<!-- Question modal -->
<div class="modal fade" id="questionModal" tabindex="-1" aria-hidden="true">
    <div class="modal-dialog modal-lg modal-dialog-centered modal-dialog-scrollable" role="document">
        <div class="modal-content">
            <div class="modal-header">
                <h5 class="modal-title" id="questionModalTitle">Add Question</h5>
                <button type="button" class="btn-close" data-bs-dismiss="modal" aria-label="Close"></button>
            </div>
            <form id="questionForm">
                <div class="modal-body">
                    <div class="row g-3">
                        <div class="col-md-3">
                            <label for="question_custom_id" class="form-label">Code <small class="text-muted">(auto if empty)</small></label>
                            <input type="text" id="question_custom_id" class="form-control" maxlength="30" placeholder="QA1">
                        </div>
                        <div class="col-md-9">
                            <label for="question_dimension" class="form-label">Dimension</label>
                            <input type="text" id="question_dimension" class="form-control" maxlength="255" placeholder="e.g., Rigor, Credibility, Relevance, Reporting">
                        </div>
                        <div class="col-12">
                            <label for="question_text" class="form-label">Question <span class="text-danger">*</span></label>
                            <textarea id="question_text" class="form-control" rows="2" required placeholder="e.g., Are the aims of the research clearly stated?"></textarea>
                        </div>
                    </div>
                    <div class="d-flex justify-content-between align-items-center mt-4 mb-2">
                        <h6 class="mb-0">Scores <span class="text-danger">*</span></h6>
                        <button type="button" class="btn btn-sm btn-outline-primary" id="addOptionBtn">
                            <i class="icon-base ri ri-add-line me-1"></i>Add score
                        </button>
                    </div>
                    <p class="text-muted small mb-2">Each score with the description of when to apply it, e.g. 1 = clearly stated, 0.5 = partially stated, 0 = not stated.</p>
                    <div id="optionsList"></div>
                    <div id="questionError" class="alert alert-danger mt-3 mb-0 d-none"></div>
                </div>
                <div class="modal-footer">
                    <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Cancel</button>
                    <button type="submit" class="btn btn-primary">Save</button>
                </div>
            </form>
        </div>
    </div>
</div>

<!-- Assessment modal -->
<div class="modal fade" id="assessmentModal" tabindex="-1" aria-hidden="true">
    <div class="modal-dialog modal-dialog-centered" role="document">
        <div class="modal-content">
            <div class="modal-header">
                <h5 class="modal-title">Add Assessment</h5>
                <button type="button" class="btn-close" data-bs-dismiss="modal" aria-label="Close"></button>
            </div>
            <form id="assessmentForm">
                <div class="modal-body">
                    <div class="mb-3">
                        <label for="assessment_name" class="form-label">Name <span class="text-danger">*</span></label>
                        <input type="text" id="assessment_name" class="form-control" required maxlength="255">
                    </div>
                    <div class="mb-3">
                        <label for="assessment_type" class="form-label">Type <span class="text-danger">*</span></label>
                        <select id="assessment_type" class="form-select" required>
                            <option value="">Select Type</option>
                            @foreach (\App\Models\QualityAssessment::TYPES as $type)
                                <option value="{{ $type }}">{{ $type }}</option>
                            @endforeach
                        </select>
                    </div>
                    <div id="assessmentAiFields" class="d-none">
                        <div class="mb-3">
                            <label for="assessment_model" class="form-label">AI Model <span class="text-danger">*</span></label>
                            <select id="assessment_model" class="form-select"></select>
                        </div>
                        <div class="mb-3">
                            <label for="assessment_template" class="form-label">Template <span class="text-danger">*</span></label>
                            <select id="assessment_template" class="form-select"></select>
                            <small class="text-muted d-block mt-1">Only this project's quality assessment templates are listed. <a href="{{ route('projects.show', $project) }}#prompt-templates">Manage templates</a></small>
                        </div>
                        <div class="mb-3">
                            <label for="assessment_temperature" class="form-label">Temperature</label>
                            <input type="number" class="form-control" id="assessment_temperature" min="0" max="2" step="0.01" value="0.1">
                            <div class="form-text">From 0 to 2. Lower values give more consistent answers.</div>
                        </div>
                    </div>
                    <div class="mb-3">
                        <label for="assessment_responsible" class="form-label">Responsible <span class="text-danger">*</span></label>
                        <select id="assessment_responsible" class="form-select" required></select>
                    </div>
                    <div class="mb-0">
                        <label for="assessment_date" class="form-label">Date <span class="text-danger">*</span></label>
                        <input type="date" id="assessment_date" class="form-control" required>
                    </div>
                    <div id="assessmentError" class="alert alert-danger mt-3 mb-0 d-none"></div>
                </div>
                <div class="modal-footer">
                    <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Cancel</button>
                    <button type="submit" class="btn btn-primary" id="assessmentSubmit">Save</button>
                </div>
            </form>
        </div>
    </div>
</div>

@include('content.projects.partials.project-steps-menu')
@endsection

@section('page-script')
<script>
document.addEventListener('DOMContentLoaded', function () {
    const base = @json(url('/projects/' . $project->id));
    const currentUserId = @json(auth()->id());
    const headers = {
        'Content-Type': 'application/json',
        'Accept': 'application/json',
        'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]').content,
        'X-Requested-With': 'XMLHttpRequest',
    };
    const esc = v => String(v ?? '').replace(/[&<>"']/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'}[c]));
    const notify = (message, type) => typeof window.showToast === 'function' ? window.showToast(message, type) : alert(message);
    const request = (url, options = {}) => fetch(url, {headers, ...options})
        .then(r => r.json().catch(() => ({})).then(body => {
            if (!r.ok || body.success === false) {
                const errors = body.errors ? Object.values(body.errors).flat().join(' ') : '';
                throw new Error(errors || body.message || 'Request failed (HTTP ' + r.status + ').');
            }
            return body;
        }));

    // ---------- Questions ----------
    let questions = [];
    let editingQuestion = null;
    const optionsList = document.getElementById('optionsList');

    function loadQuestions() {
        return request(base + '/quality-questions').then(body => {
            questions = body.data || [];
            renderQuestions();
        }).catch(err => {
            document.getElementById('questionsBody').innerHTML = '<tr><td colspan="5" class="text-danger">' + esc(err.message) + '</td></tr>';
        });
    }

    function renderQuestions() {
        const body = document.getElementById('questionsBody');
        if (!questions.length) {
            body.innerHTML = '<tr><td colspan="5" class="text-muted">No questions yet. Add the questions of the quality assessment.</td></tr>';
            document.getElementById('questionsSummary').textContent = '';
            return;
        }
        body.innerHTML = questions.map(q =>
            '<tr>' +
            '<td><span class="badge bg-label-primary">' + esc(q.custom_id) + '</span></td>' +
            '<td>' + (q.dimension ? esc(q.dimension) : '<span class="text-muted">-</span>') + '</td>' +
            '<td>' + esc(q.question) + '</td>' +
            '<td><ul class="list-unstyled mb-0 small">' + q.options.map(o =>
                '<li class="mb-1"><span class="badge bg-label-secondary me-1">' + esc(o.label) + '</span>' + esc(o.description || '') + '</li>'
            ).join('') + '</ul></td>' +
            '<td class="text-nowrap">' +
            '<button type="button" class="btn btn-sm btn-icon btn-label-primary me-1" title="Edit" data-edit-question="' + q.id + '"><i class="icon-base ri ri-pencil-line"></i></button>' +
            '<button type="button" class="btn btn-sm btn-icon btn-label-danger" title="Delete" data-delete-question="' + q.id + '"><i class="icon-base ri ri-delete-bin-line"></i></button>' +
            '</td></tr>'
        ).join('');
        const max = questions.reduce((sum, q) => sum + (q.max_score || 0), 0);
        document.getElementById('questionsSummary').textContent =
            questions.length + (questions.length === 1 ? ' question' : ' questions') + ' · maximum total score ' + Math.round(max * 100) / 100;
    }

    function addOptionRow(score = '', description = '') {
        const row = document.createElement('div');
        row.className = 'row g-2 mb-2 align-items-start option-row';
        row.innerHTML =
            '<div class="col-3 col-md-2"><input type="number" step="0.01" class="form-control form-control-sm option-score" placeholder="Score" required></div>' +
            '<div class="col"><textarea class="form-control form-control-sm option-description" rows="1" placeholder="When to apply this score"></textarea></div>' +
            '<div class="col-auto"><button type="button" class="btn btn-sm btn-icon btn-label-danger option-remove" title="Remove"><i class="icon-base ri ri-close-line"></i></button></div>';
        row.querySelector('.option-score').value = score;
        row.querySelector('.option-description').value = description;
        optionsList.appendChild(row);
    }

    optionsList.addEventListener('click', function (e) {
        const remove = e.target.closest('.option-remove');
        if (!remove) return;
        if (optionsList.querySelectorAll('.option-row').length <= 1) {
            notify('A question needs at least one score.', 'warning');
            return;
        }
        remove.closest('.option-row').remove();
    });
    document.getElementById('addOptionBtn').addEventListener('click', () => addOptionRow());

    window.openQuestionModal = function (question = null) {
        editingQuestion = question;
        document.getElementById('questionModalTitle').textContent = question ? 'Edit Question ' + question.custom_id : 'Add Question';
        document.getElementById('question_custom_id').value = question ? question.custom_id : '';
        document.getElementById('question_dimension').value = question ? (question.dimension || '') : '';
        document.getElementById('question_text').value = question ? question.question : '';
        document.getElementById('questionError').classList.add('d-none');
        optionsList.innerHTML = '';
        if (question) {
            question.options.forEach(o => addOptionRow(o.score, o.description || ''));
        } else {
            addOptionRow(1, 'Yes');
            addOptionRow(0.5, 'Partially');
            addOptionRow(0, 'No');
        }
        bootstrap.Modal.getOrCreateInstance(document.getElementById('questionModal')).show();
    };

    document.getElementById('questionsBody').addEventListener('click', function (e) {
        const edit = e.target.closest('[data-edit-question]');
        if (edit) {
            openQuestionModal(questions.find(q => q.id === parseInt(edit.dataset.editQuestion, 10)));
            return;
        }
        const del = e.target.closest('[data-delete-question]');
        if (del) {
            const q = questions.find(q => q.id === parseInt(del.dataset.deleteQuestion, 10));
            if (!q || !confirm('Delete question ' + q.custom_id + '? The scores given to it in every assessment are deleted too.')) return;
            request(base + '/quality-questions/' + q.id, {method: 'DELETE'})
                .then(body => { notify(body.message, 'success'); loadQuestions(); })
                .catch(err => notify(err.message, 'error'));
        }
    });

    document.getElementById('questionForm').addEventListener('submit', function (e) {
        e.preventDefault();
        const payload = {
            custom_id: document.getElementById('question_custom_id').value.trim(),
            dimension: document.getElementById('question_dimension').value.trim(),
            question: document.getElementById('question_text').value.trim(),
            options: Array.from(optionsList.querySelectorAll('.option-row')).map(row => ({
                score: row.querySelector('.option-score').value,
                description: row.querySelector('.option-description').value.trim(),
            })),
        };
        const url = base + '/quality-questions' + (editingQuestion ? '/' + editingQuestion.id : '');
        request(url, {method: editingQuestion ? 'PUT' : 'POST', body: JSON.stringify(payload)})
            .then(body => {
                bootstrap.Modal.getInstance(document.getElementById('questionModal')).hide();
                notify(body.message, 'success');
                loadQuestions();
            })
            .catch(err => {
                const box = document.getElementById('questionError');
                box.textContent = err.message;
                box.classList.remove('d-none');
            });
    });

    // ---------- Assessments ----------
    const statusBadge = {
        processing: '<span class="badge bg-label-info ms-1">Processing</span>',
        completed: '<span class="badge bg-label-success ms-1">Completed</span>',
        incomplete: '',
    };

    function loadAssessments() {
        return request(base + '/quality-assessments').then(body => {
            const rows = body.data || [];
            const tbody = document.getElementById('assessmentsBody');
            if (!rows.length) {
                tbody.innerHTML = '<tr><td colspan="8" class="text-muted">No assessments yet.</td></tr>';
                return;
            }
            tbody.innerHTML = rows.map(a =>
                '<tr>' +
                '<td><a href="' + esc(a.url) + '" class="fw-semibold">' + esc(a.name) + '</a></td>' +
                '<td>' + esc(a.type) + '</td>' +
                '<td>' + esc(a.ai_model || '-') + '</td>' +
                '<td>' + esc(a.template || '-') + '</td>' +
                '<td>' + esc(a.responsible || '-') + '</td>' +
                '<td class="text-nowrap">' + esc(a.date || '') + '</td>' +
                '<td style="min-width: 140px;"><div class="d-flex justify-content-between small"><span>' + a.assessed + ' / ' + a.total + '</span>' + (statusBadge[a.status] || '') + '</div>' +
                '<div class="progress mt-1" style="height: 6px;"><div class="progress-bar" style="width: ' + a.progress + '%"></div></div></td>' +
                '<td class="text-nowrap">' +
                '<a href="' + esc(a.url) + '" class="btn btn-sm btn-icon btn-label-primary me-1" title="Open"><i class="icon-base ri ri-eye-line"></i></a>' +
                '<a href="' + esc(a.url) + '/download" class="btn btn-sm btn-icon btn-label-success me-1" title="Download Excel"><i class="icon-base ri ri-file-excel-2-line"></i></a>' +
                '<button type="button" class="btn btn-sm btn-icon btn-label-danger" title="Delete" data-delete-assessment="' + a.id + '" data-name="' + esc(a.name) + '"><i class="icon-base ri ri-delete-bin-line"></i></button>' +
                '</td></tr>'
            ).join('');
            // Refresh while an AI assessment is running
            if (rows.some(a => a.status === 'processing')) {
                clearTimeout(window.qualityRefreshTimer);
                window.qualityRefreshTimer = setTimeout(loadAssessments, 10000);
            }
        }).catch(err => {
            document.getElementById('assessmentsBody').innerHTML = '<tr><td colspan="8" class="text-danger">' + esc(err.message) + '</td></tr>';
        });
    }

    document.getElementById('assessmentsBody').addEventListener('click', function (e) {
        const del = e.target.closest('[data-delete-assessment]');
        if (!del || !confirm('Delete the assessment "' + del.dataset.name + '" and all its scores?')) return;
        request(base + '/quality-assessments/' + del.dataset.deleteAssessment, {method: 'DELETE'})
            .then(body => { notify(body.message, 'success'); loadAssessments(); })
            .catch(err => notify(err.message, 'error'));
    });

    const typeSelect = document.getElementById('assessment_type');
    const fillSelect = (select, items, placeholder, label = i => i.name) => {
        select.innerHTML = '<option value="">' + esc(placeholder) + '</option>' +
            items.map(i => '<option value="' + i.id + '">' + esc(label(i)) + '</option>').join('');
    };

    function loadAssessmentOptions() {
        const type = typeSelect.value;
        const isAi = type === 'AI OpenRouter' || type === 'AI Local';
        document.getElementById('assessmentAiFields').classList.toggle('d-none', !isAi);
        return request(base + '/quality-assessments/options?type=' + encodeURIComponent(type)).then(body => {
            fillSelect(document.getElementById('assessment_model'), body.models || [],
                (body.models || []).length ? 'Select AI Model' : 'No models of this type in Settings');
            fillSelect(document.getElementById('assessment_template'), body.templates || [],
                (body.templates || []).length ? 'Select Template' : 'No quality assessment templates yet');
            const responsible = document.getElementById('assessment_responsible');
            const selected = responsible.value;
            fillSelect(responsible, body.users || [], 'Select Responsible', u => u.name + ' (' + u.email + ')');
            responsible.value = selected || String(currentUserId);
        });
    }
    typeSelect.addEventListener('change', loadAssessmentOptions);

    window.openAssessmentModal = function () {
        if (!questions.length) {
            notify('Add the quality assessment questions before creating an assessment.', 'warning');
            return;
        }
        document.getElementById('assessmentForm').reset();
        document.getElementById('assessment_date').value = new Date().toISOString().slice(0, 10);
        document.getElementById('assessmentError').classList.add('d-none');
        loadAssessmentOptions();
        bootstrap.Modal.getOrCreateInstance(document.getElementById('assessmentModal')).show();
    };

    document.getElementById('assessmentForm').addEventListener('submit', function (e) {
        e.preventDefault();
        const type = typeSelect.value;
        const isAi = type !== 'Human';
        const payload = {
            name: document.getElementById('assessment_name').value.trim(),
            type: type,
            ai_model_id: isAi ? document.getElementById('assessment_model').value || null : null,
            template_id: isAi ? document.getElementById('assessment_template').value || null : null,
            temperature: isAi ? document.getElementById('assessment_temperature').value : null,
            responsible_id: document.getElementById('assessment_responsible').value,
            date: document.getElementById('assessment_date').value,
        };
        const submit = document.getElementById('assessmentSubmit');
        submit.disabled = true;
        request(base + '/quality-assessments', {method: 'POST', body: JSON.stringify(payload)})
            .then(body => {
                if (body.redirect_url) {
                    window.location.href = body.redirect_url;
                    return;
                }
                bootstrap.Modal.getInstance(document.getElementById('assessmentModal')).hide();
                notify(body.message, 'success');
                loadAssessments();
            })
            .catch(err => {
                const box = document.getElementById('assessmentError');
                box.textContent = err.message;
                box.classList.remove('d-none');
            })
            .finally(() => { submit.disabled = false; });
    });

    loadQuestions();
    loadAssessments();
});
</script>
@endsection

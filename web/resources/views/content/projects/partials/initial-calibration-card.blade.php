{{--
    Sample calibration card of the Initial Selection page (shown when the project has the option on).
    Its content comes from GET /projects/{project}/initial-calibration (App\Services\SampleCalibration::state).
--}}
<div class="row mb-4">
    <div class="col-12">
        <div class="card" id="calibrationCard">
            <div class="card-header d-flex justify-content-between align-items-center flex-wrap gap-2">
                <h5 class="card-title mb-0">
                    <i class="icon-base ri ri-scales-3-line me-2"></i>Sample calibration
                    <small class="text-muted fw-normal ms-2">AI screens the rest only after matching the human decisions on a random sample</small>
                </h5>
                <button type="button" class="btn btn-sm btn-outline-secondary" onclick="refreshCalibrationCard()">
                    <i class="icon-base ri ri-refresh-line me-1"></i>Refresh
                </button>
            </div>
            <div class="card-body">
                <ol class="calibration-steps list-unstyled d-flex flex-wrap gap-2 mb-4" id="calibrationSteps"></ol>
                <div id="calibrationBody"><div class="text-muted">Loading...</div></div>
            </div>
        </div>
    </div>
</div>

<!-- Apply an approved configuration to the rest -->
<div class="modal fade" id="calibrationApplyModal" tabindex="-1" aria-hidden="true">
    <div class="modal-dialog modal-dialog-centered" role="document">
        <div class="modal-content">
            <div class="modal-header">
                <h5 class="modal-title">Apply to the rest of the studies</h5>
                <button type="button" class="btn-close" data-bs-dismiss="modal" aria-label="Close"></button>
            </div>
            <div class="modal-body">
                <p id="calibrationApplyText" class="mb-3"></p>
                <div class="mb-3">
                    <label for="calibrationApplyRuns" class="form-label">Runs</label>
                    <select id="calibrationApplyRuns" class="form-select">
                        <option value="1">1 run</option>
                        <option value="2">2 runs</option>
                        <option value="3">3 runs</option>
                    </select>
                    <small class="text-muted d-block mt-1" id="calibrationApplyRunsHelp">Optional. With a temperature above zero, studies where the runs disagree go to human review.</small>
                </div>
                <div class="form-check d-none" id="calibrationApplyConfirmRow">
                    <input class="form-check-input" type="checkbox" id="calibrationApplyConfirm">
                    <label class="form-check-label" for="calibrationApplyConfirm">
                        This configuration is <strong>borderline</strong> (less than the margin above a threshold): near the thresholds the sample does not tell well who passes. I confirm applying it.
                    </label>
                </div>
            </div>
            <div class="modal-footer">
                <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Cancel</button>
                <button type="button" class="btn btn-primary" id="calibrationApplySubmit">Apply and start processing</button>
            </div>
        </div>
    </div>
</div>

<style>
    .calibration-steps li { padding: .25rem .75rem; border-radius: 1rem; font-size: .8rem; background: var(--bs-gray-100, #f5f5f9); color: var(--bs-secondary-color, #6d6b77); }
    .calibration-steps li.done { background: rgba(var(--bs-success-rgb), .12); color: var(--bs-success); }
    .calibration-steps li.current { background: rgba(var(--bs-primary-rgb), .15); color: var(--bs-primary); font-weight: 600; }
    #calibrationCard .calibration-section + .calibration-section { border-top: 1px solid var(--bs-border-color); padding-top: 1rem; margin-top: 1rem; }
    #calibrationCard .calibration-section h6 { margin-bottom: .5rem; }
    #calibrationCard table td, #calibrationCard table th { white-space: nowrap; vertical-align: middle; }
</style>

<script>
(function () {
    const projectId = {{ $project->id }};
    const base = '/projects/' + projectId + '/initial-calibration';
    const isOwner = @json($project->user_id === auth()->id());
    let state = null;
    let timer = null;
    let applyConfig = null;

    const esc = v => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
    const fmt = (v, d = 3) => (v === null || v === undefined) ? 'n/a' : Number(v).toFixed(d);
    const ci = c => (c && c.low !== null && c.low !== undefined) ? '<small class="text-muted d-block">' + fmt(c.low, 2) + ' – ' + fmt(c.high, 2) + '</small>' : '';
    const toast = (msg, type) => (typeof window.showToast === 'function') ? window.showToast(msg, type) : alert(msg);
    const csrf = () => document.querySelector('meta[name="csrf-token"]').getAttribute('content');

    const SEALS = {
        approved: ['bg-success', 'Approved'],
        borderline: ['bg-warning', 'Borderline'],
        rejected: ['bg-danger', 'Rejected'],
        insufficient: ['bg-secondary', 'Insufficient sample'],
        waiting_reference: ['bg-label-info', 'Waiting for the human decisions'],
        processing: ['bg-label-secondary', 'Processing'],
    };
    const STEPS = [
        ['draw', '1 Draw the sample'],
        ['humans', '2 Human double screening'],
        ['ai', '3 Test AI configurations'],
        ['evaluate', '4 Evaluate'],
        ['apply', '5 Apply to the rest'],
        ['consolidate', '6 Consolidate'],
    ];

    function api(method, path, body) {
        return fetch(base + path, {
            method: method,
            headers: { 'Content-Type': 'application/json', 'Accept': 'application/json', 'X-CSRF-TOKEN': csrf() },
            body: body ? JSON.stringify(body) : undefined,
        }).then(r => r.json().then(data => ({ ok: r.ok, data }))).then(({ ok, data }) => {
            if (!ok || !data.success) {
                const errors = data.errors ? Object.values(data.errors).flat().join(' ') : '';
                throw new Error(errors || data.message || 'Request failed');
            }
            return data;
        });
    }

    function act(method, path, body, button) {
        if (button) button.disabled = true;
        return api(method, path, body).then(data => {
            toast(data.message, 'success');
            if (data.data) { state = data.data; render(); }
            reloadTables();
            return data;
        }).catch(e => toast(e.message, 'error')).finally(() => { if (button) button.disabled = false; });
    }

    function reloadTables() {
        if (window.studiesTable) window.studiesTable.ajax.reload(null, false);
        if (typeof initialScreeningsTable !== 'undefined' && initialScreeningsTable) initialScreeningsTable.ajax.reload(null, false);
    }

    function refresh() {
        return api('GET', '').then(data => { state = data.data; render(); }).catch(e => {
            document.getElementById('calibrationBody').innerHTML = '<div class="alert alert-danger mb-0">' + esc(e.message) + '</div>';
        });
    }
    window.refreshCalibrationCard = refresh;

    window.openSampleScreeningModal = function (tipo) {
        const modalEl = document.getElementById('createInitialScreeningModal');
        const scope = document.getElementById('screening_scope');
        const tipoField = document.getElementById('screening_tipo');
        const modal = bootstrap.Modal.getOrCreateInstance(modalEl);
        modalEl.addEventListener('shown.bs.modal', function once() {
            modalEl.removeEventListener('shown.bs.modal', once);
            if (scope) scope.value = 'sample';
            if (tipo) {
                tipoField.value = tipo;
                tipoField.dispatchEvent(new Event('change'));
            }
        });
        modal.show();
    };

    window.filterCalibrationStudies = function (value) {
        const select = document.getElementById('calibrationFilter');
        if (!select) return;
        select.value = value;
        jQuery(select).trigger('change');
        document.getElementById('studiesTable').scrollIntoView({ behavior: 'smooth' });
    };

    function render() {
        const settingsOpen = !!document.querySelector('#calSettings.show');
        renderSteps();
        const c = state.calibration;
        let html = '';
        html += c ? sampleSection(c) : drawSection();
        if (c) {
            html += humanSection(c);
            html += aiSection(c);
            html += restSection(c);
        }
        html += settingsSection();
        document.getElementById('calibrationBody').innerHTML = html;
        if (settingsOpen) document.getElementById('calSettings').classList.add('show');
        bind();
        schedule();
    }

    function renderSteps() {
        const order = STEPS.map(s => s[0]);
        const current = state.stage === 'done' ? order.length : order.indexOf(state.stage);
        document.getElementById('calibrationSteps').innerHTML = STEPS.map(([key, label], i) =>
            '<li class="' + (i < current ? 'done' : (i === current ? 'current' : '')) + '">' + (i < current ? '<i class="icon-base ri ri-check-line me-1"></i>' : '') + esc(label) + '</li>'
        ).join('');
    }

    function drawSection() {
        const s = state.settings;
        return '<div class="calibration-section">' +
            '<h6>1. Draw the sample</h6>' +
            '<p class="text-muted small mb-2">The studies are drawn at random among the ' + state.eligible + ' kept after the duplicates phase (databases export records by relevance, so taking the first ones would bias the sample). The seed is recorded so the draw can be reproduced.</p>' +
            '<div class="d-flex flex-wrap align-items-end gap-2">' +
                '<div><label class="form-label small mb-1" for="calDrawFraction">Fraction (%)</label><input type="number" class="form-control form-control-sm" id="calDrawFraction" min="1" max="100" step="0.1" value="' + (s.fraction * 100) + '" style="width:110px"></div>' +
                '<div><label class="form-label small mb-1" for="calDrawSeed">Seed (optional)</label><input type="number" class="form-control form-control-sm" id="calDrawSeed" min="1" placeholder="random" style="width:150px"></div>' +
                '<button type="button" class="btn btn-sm btn-primary" id="calDrawBtn"' + (state.eligible ? '' : ' disabled') + '><i class="icon-base ri ri-shuffle-line me-1"></i>Draw sample</button>' +
            '</div></div>';
    }

    function sampleSection(c) {
        const approved = !!c.approval;
        return '<div class="calibration-section">' +
            '<h6>1. Sample</h6>' +
            '<p class="mb-2"><strong>' + c.sample_size + '</strong> of ' + state.eligible + ' studies (' + fmt(c.fraction * 100, 1) + '%), seed <code>' + esc(c.seed) + '</code>' +
                (c.created_at ? ', drawn ' + esc(c.created_at) + (c.created_by ? ' by ' + esc(c.created_by) : '') : '') + '. Rest: ' + c.rest_size + ' studies. ' +
                '<a href="javascript:void(0)" onclick="filterCalibrationStudies(\'sample\')">Show the sample</a></p>' +
            (approved ? '' :
            '<div class="d-flex flex-wrap align-items-end gap-2">' +
                '<div><label class="form-label small mb-1" for="calEnlargeFraction">Enlarge to (%)</label><input type="number" class="form-control form-control-sm" id="calEnlargeFraction" min="1" max="100" step="0.1" value="' + Math.min(100, Math.round(c.fraction * 100) + 10) + '" style="width:110px"></div>' +
                '<button type="button" class="btn btn-sm btn-outline-primary" id="calEnlargeBtn"><i class="icon-base ri ri-add-line me-1"></i>Enlarge sample</button>' +
                (isOwner && !c.has_screenings ? '<button type="button" class="btn btn-sm btn-outline-danger" id="calResetBtn"><i class="icon-base ri ri-delete-bin-line me-1"></i>Delete sample</button>' : '') +
            '</div>') +
            '</div>';
    }

    function humanSection(c) {
        const ref = c.reference;
        const h = c.humans;
        const enough = ref.included >= ref.min_included;
        let list = h.screenings.length
            ? h.screenings.map(s => '<li>' + esc(s.name) + (s.responsible ? ' (' + esc(s.responsible) + ')' : '') + ': ' + s.decided + ' of ' + c.sample_size + ' decided</li>').join('')
            : '<li class="text-muted">No human screening of the sample yet.</li>';
        let agreement = '';
        if (h.screenings.length >= 2) {
            agreement = '<p class="mb-1">Agreement between the first two human screenings: kappa <strong>' + fmt(h.kappa) + '</strong> on ' + h.compared + ' studies decided by both. ' +
                (h.divergent ? '<a href="javascript:void(0)" onclick="filterCalibrationStudies(\'divergent\')"><i class="icon-base ri ri-error-warning-line text-warning"></i> ' + h.divergent + ' divergences</a>: resolve them in the study decision below, which is the reference.' : 'No divergences.') + '</p>';
        } else {
            agreement = '<p class="mb-1 text-muted">Two human screenings of the sample are needed to measure their agreement.</p>';
        }
        return '<div class="calibration-section">' +
            '<div class="d-flex justify-content-between align-items-center flex-wrap gap-2"><h6 class="mb-0">2. Human double screening</h6>' +
            '<button type="button" class="btn btn-sm btn-outline-primary" onclick="openSampleScreeningModal(\'Human\')"><i class="icon-base ri ri-user-add-line me-1"></i>Add human screening of the sample</button></div>' +
            '<ul class="mb-2 mt-2">' + list + '</ul>' + agreement +
            '<p class="mb-0">Reference (the study decision in the table below): <strong>' + ref.decided + ' of ' + c.sample_size + '</strong> decided, ' +
                '<span class="' + (enough ? 'text-success' : 'text-danger') + '">' + ref.included + ' included</span> (minimum ' + ref.min_included + '), ' + ref.excluded + ' excluded.' +
                (ref.decided < c.sample_size ? ' The evaluation runs when every sample study has a decision.' : '') +
                (ref.complete && !enough ? ' <strong>Insufficient sample:</strong> enlarge the sample or use broader criteria in this step.' : '') + '</p>' +
            '</div>';
    }

    function aiSection(c) {
        let rows = c.configs.map(cfg => {
            const seal = SEALS[cfg.seal] || ['bg-secondary', cfg.seal];
            const m = cfg.metrics;
            const suggested = c.suggested_id === cfg.id;
            const progress = cfg.processed < cfg.total ? '<small class="text-muted d-block">' + cfg.processed + ' / ' + cfg.total + '</small>' : '';
            const canApply = ['approved', 'borderline'].includes(cfg.seal);
            return '<tr' + (suggested ? ' class="table-success"' : '') + '>' +
                '<td>' + (suggested ? '<i class="icon-base ri ri-star-fill text-warning me-1" title="Suggested: highest recall, then kappa, then lowest cost"></i>' : '') +
                    '<a href="/projects/' + projectId + '/initial-screenings/' + cfg.id + '">' + esc(cfg.name) + '</a>' +
                    '<small class="text-muted d-block">' + esc(cfg.model || '-') + ' · ' + esc(cfg.template || '-') + ' · T ' + esc(cfg.temperature ?? '-') + (cfg.reasoning_effort ? ' · reasoning ' + esc(cfg.reasoning_effort) : '') + '</small></td>' +
                '<td>' + (m ? fmt(m.recall) + ci(cfg.ci.recall) : '-') + '</td>' +
                '<td>' + (m ? fmt(m.precision) + ci(cfg.ci.precision) : '-') + '</td>' +
                '<td>' + (m ? fmt(m.kappa) + ci(cfg.ci.kappa) : '-') + '</td>' +
                '<td>' + (m ? fmt(m.accuracy) + ci(cfg.ci.accuracy) : '-') + '</td>' +
                '<td>' + cfg.unparsed + '</td>' +
                '<td>$' + fmt(cfg.cost, 4) + '</td>' +
                '<td><span class="badge ' + seal[0] + '">' + esc(seal[1]) + '</span>' + progress +
                    (cfg.reasons && cfg.reasons.length ? '<small class="text-muted d-block" style="white-space:normal;max-width:260px">' + cfg.reasons.map(esc).join('; ') + '</small>' : '') + '</td>' +
                '<td>' + (canApply ? '<button type="button" class="btn btn-sm ' + (cfg.seal === 'approved' ? 'btn-success' : 'btn-warning') + ' cal-apply-btn" data-id="' + cfg.id + '">Apply to the rest</button>' : '') + '</td>' +
                '</tr>';
        }).join('');
        const table = c.configs.length
            ? '<div class="table-responsive"><table class="table table-sm mb-2"><thead><tr><th>Configuration</th><th>Recall</th><th>Precision</th><th>Kappa</th><th>Accuracy</th><th title="Responses that could not be interpreted: counted as inclusions">Not interpreted</th><th>Cost</th><th>Seal</th><th></th></tr></thead><tbody>' + rows + '</tbody></table></div>'
            : '<p class="text-muted mb-2">No AI configuration tested on the sample yet. Vary the model, template and temperature.</p>';
        const s = state.settings;
        return '<div class="calibration-section">' +
            '<div class="d-flex justify-content-between align-items-center flex-wrap gap-2"><h6 class="mb-0">3–4. AI configurations on the sample</h6>' +
            '<div class="d-flex gap-2"><button type="button" class="btn btn-sm btn-outline-primary" onclick="openSampleScreeningModal(\'AI OpenRouter\')"><i class="icon-base ri ri-robot-2-line me-1"></i>Add AI configuration (OpenRouter)</button>' +
            '<button type="button" class="btn btn-sm btn-outline-primary" onclick="openSampleScreeningModal(\'AI Local\')"><i class="icon-base ri ri-cpu-line me-1"></i>Add AI configuration (local)</button></div></div>' +
            '<p class="text-muted small mt-2 mb-2">Approved: recall &ge; ' + fmt(s.recall, 2) + ' and kappa &ge; ' + fmt(s.kappa, 2) + ' against the human decisions' + (s.require_ci ? ' (lower bound of the 95% interval too)' : '') +
                '; borderline when less than ' + fmt(s.margin, 2) + ' above a threshold. 95% bootstrap intervals below each value. A response that could not be interpreted counts as an inclusion.</p>' +
            table + '</div>';
    }

    function restSection(c) {
        const a = c.approval;
        if (!a) {
            return '<div class="calibration-section"><h6>5–6. Rest of the studies</h6><p class="text-muted mb-0">Apply an approved configuration to screen the ' + c.rest_size + ' studies out of the sample. If none is approved, test another configuration or go on with human screening.</p></div>';
        }
        const current = c.rest_screenings.filter(r => r.current);
        const runs = current.map(r => '<li><a href="/projects/' + projectId + '/initial-screenings/' + r.id + '">' + esc(r.name) + '</a>: ' + r.processed + ' of ' + r.total + ' processed</li>').join('');
        const done = current.length && current.every(r => r.processed >= r.total);
        const cons = c.consolidation;
        let consText = '';
        if (cons) {
            consText = '<p class="mb-1">Last consolidation' + (cons.at ? ' ' + esc(cons.at) : '') + (cons.by ? ' by ' + esc(cons.by) : '') + ': <strong>' + cons.included + '</strong> included, <strong>' + cons.excluded + '</strong> excluded, <strong>' + cons.review + '</strong> for human review (' +
                'weak exclusion ' + cons.review_reasons.weak_exclusion + ', not interpreted ' + cons.review_reasons.unparsed + ', runs disagree ' + cons.review_reasons.disagreement + '), ' + cons.kept_human + ' human decisions kept' +
                (cons.pending ? ', ' + cons.pending + ' without an AI response yet' : '') + '.</p>';
        }
        const pending = state.pending_review;
        return '<div class="calibration-section">' +
            '<h6>5–6. Rest of the studies</h6>' +
            '<p class="mb-1">Approved configuration: <strong>' + esc(a.screening_name) + '</strong> (' + esc(a.model || '-') + ', recall ' + fmt(a.metrics && a.metrics.recall) + ', kappa ' + fmt(a.metrics && a.metrics.kappa) + ')' +
                (a.confirmed_borderline ? ' <span class="badge bg-warning">borderline, confirmed</span>' : '') + ', applied' + (a.approved_by ? ' by ' + esc(a.approved_by) : '') + (a.approved_at ? ' ' + esc(a.approved_at) : '') + '.</p>' +
            '<ul class="mb-2">' + runs + '</ul>' + consText +
            '<div class="d-flex flex-wrap align-items-center gap-2">' +
                '<button type="button" class="btn btn-sm btn-primary" id="calConsolidateBtn"><i class="icon-base ri ri-git-merge-line me-1"></i>Consolidate</button>' +
                (done ? '' : '<small class="text-muted">Processing is not finished: studies without a response are left as they are and can be consolidated later.</small>') +
                (pending ? '<a href="javascript:void(0)" class="ms-auto" onclick="filterCalibrationStudies(\'review\')"><i class="icon-base ri ri-eye-line me-1"></i>' + pending + ' studies to review (N/A)</a>' : '') +
            '</div>' +
            '<small class="text-muted d-block mt-2">Consolidation records inclusions and firm exclusions (a criterion with an extreme score: exclusion 7 or inclusion 1). Weak exclusions, responses not interpreted and runs that disagree stay N/A for human review. Decisions a person already gave are never changed.</small>' +
            '</div>';
    }

    function settingsSection() {
        const s = state.settings;
        const input = (id, label, value, attrs) => '<div><label class="form-label small mb-1" for="' + id + '">' + label + '</label><input type="number" class="form-control form-control-sm" id="' + id + '" value="' + value + '" ' + attrs + ' style="width:110px"></div>';
        return '<div class="calibration-section">' +
            '<a class="small" data-bs-toggle="collapse" href="#calSettings" role="button"><i class="icon-base ri ri-settings-3-line me-1"></i>Thresholds</a>' +
            '<div class="collapse" id="calSettings"><div class="d-flex flex-wrap align-items-end gap-2 mt-2">' +
                input('calSetRecall', 'Recall', s.recall, 'min="0" max="1" step="0.01"') +
                input('calSetKappa', 'Kappa', s.kappa, 'min="-1" max="1" step="0.01"') +
                input('calSetMin', 'Min. included', s.min_included, 'min="1" step="1"') +
                input('calSetMargin', 'Margin', s.margin, 'min="0" max="0.5" step="0.01"') +
                input('calSetFraction', 'Fraction (%)', s.fraction * 100, 'min="1" max="100" step="0.1"') +
                '<div class="form-check mb-1"><input class="form-check-input" type="checkbox" id="calSetCi"' + (s.require_ci ? ' checked' : '') + '><label class="form-check-label small" for="calSetCi">Require the 95% interval lower bound</label></div>' +
                '<button type="button" class="btn btn-sm btn-outline-primary" id="calSettingsBtn">Save thresholds</button>' +
            '</div><small class="text-muted d-block mt-1">Defaults (recall 0.90, kappa 0.80, at least 30 included studies, margin 0.03, 20% sample) from: Heller F, Ziegler A, Stoeger H. Systematically evaluating LLM-based title-abstract screening configurations: toward a workflow for systematic reviews. <em>Systematic Reviews</em>. 2026;15:314. <a href="https://doi.org/10.1186/s13643-026-03397-2" target="_blank" rel="noopener">doi:10.1186/s13643-026-03397-2</a></small></div>' +
            '</div>';
    }

    function bind() {
        const on = (id, fn) => { const el = document.getElementById(id); if (el) el.addEventListener('click', () => fn(el)); };
        on('calDrawBtn', btn => act('POST', '/draw', {
            fraction: document.getElementById('calDrawFraction').value,
            seed: document.getElementById('calDrawSeed').value || null,
        }, btn));
        on('calEnlargeBtn', btn => act('POST', '/enlarge', { fraction: document.getElementById('calEnlargeFraction').value }, btn));
        on('calResetBtn', btn => { if (confirm('Delete the sample? A new draw can be made afterwards.')) act('DELETE', '', null, btn); });
        on('calSettingsBtn', btn => act('POST', '/settings', {
            recall: document.getElementById('calSetRecall').value,
            kappa: document.getElementById('calSetKappa').value,
            min_included: document.getElementById('calSetMin').value,
            margin: document.getElementById('calSetMargin').value,
            fraction: document.getElementById('calSetFraction').value,
            require_ci: document.getElementById('calSetCi').checked,
        }, btn));
        on('calConsolidateBtn', btn => {
            if (confirm('Record the AI decisions on the rest of the studies? Doubtful cases stay N/A for human review; decisions a person already gave are kept.')) {
                act('POST', '/consolidate', null, btn);
            }
        });
        document.querySelectorAll('.cal-apply-btn').forEach(btn => btn.addEventListener('click', () => openApply(parseInt(btn.dataset.id, 10))));
    }

    function openApply(id) {
        applyConfig = state.calibration.configs.find(c => c.id === id);
        if (!applyConfig) return;
        const borderline = applyConfig.seal === 'borderline';
        const m = applyConfig.metrics;
        document.getElementById('calibrationApplyText').innerHTML = 'A new screening with the configuration <strong>' + esc(applyConfig.name) + '</strong> (' + esc(applyConfig.model || '-') + ', template ' + esc(applyConfig.template || '-') + ', temperature ' + esc(applyConfig.temperature ?? '-') + (applyConfig.reasoning_effort ? ', reasoning effort ' + esc(applyConfig.reasoning_effort) : '') + ') will screen the <strong>' + state.calibration.rest_size + '</strong> studies out of the sample. ' +
            'On the sample: recall ' + fmt(m.recall) + ', precision ' + fmt(m.precision) + ', kappa ' + fmt(m.kappa) + '.' +
            (state.calibration.approval ? '<br><span class="text-warning">A configuration was already applied; this replaces it for the next consolidation.</span>' : '');
        const runs = document.getElementById('calibrationApplyRuns');
        const canRepeat = Number(applyConfig.temperature) > 0;
        runs.value = '1';
        runs.disabled = !canRepeat;
        document.getElementById('calibrationApplyRunsHelp').textContent = canRepeat
            ? 'Optional. Studies where the runs disagree go to human review; each run costs the same as one.'
            : 'Repeated runs only make sense with a temperature above zero.';
        document.getElementById('calibrationApplyConfirmRow').classList.toggle('d-none', !borderline);
        document.getElementById('calibrationApplyConfirm').checked = false;
        bootstrap.Modal.getOrCreateInstance(document.getElementById('calibrationApplyModal')).show();
    }

    document.addEventListener('DOMContentLoaded', function () {
        document.getElementById('calibrationApplySubmit').addEventListener('click', function () {
            if (!applyConfig) return;
            const borderline = applyConfig.seal === 'borderline';
            if (borderline && !document.getElementById('calibrationApplyConfirm').checked) {
                toast('Confirm the borderline configuration to apply it.', 'error');
                return;
            }
            const btn = this;
            act('POST', '/apply', {
                screening_id: applyConfig.id,
                confirm: borderline,
                runs: parseInt(document.getElementById('calibrationApplyRuns').value, 10),
            }, btn).then(data => {
                if (data) bootstrap.Modal.getInstance(document.getElementById('calibrationApplyModal')).hide();
            });
        });
        refresh();
    });

    // While AI screenings of the sample or the rest are processing, refresh every 10 seconds
    function schedule() {
        clearTimeout(timer);
        const c = state && state.calibration;
        if (!c) return;
        const busy = c.configs.some(cfg => cfg.processed < cfg.total)
            || c.rest_screenings.some(r => r.current && r.processed < r.total);
        if (busy) timer = setTimeout(function () {
            // Do not redraw under someone typing in the card
            if (document.getElementById('calibrationBody').contains(document.activeElement) && document.activeElement.tagName === 'INPUT') {
                schedule();
                return;
            }
            refresh();
        }, 10000);
    }
})();
</script>

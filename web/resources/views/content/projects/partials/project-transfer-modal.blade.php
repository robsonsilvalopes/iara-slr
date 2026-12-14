{{--
    Export / Import Project modal for the project page. Export: the chosen planning sections
    (protocol, framework, search strings, questions, criteria, prompt templates) as a JSON file.
    Import (owner only): reads such a file and adds the chosen sections to this project.
    Needs $project.
--}}
@php
    $transferSections = \App\Http\Controllers\ProjectController::EXPORT_SECTIONS;
    $transferCanImport = $project->user_id === auth()->id();
@endphp
<div class="modal fade" id="projectTransferModal" tabindex="-1" aria-hidden="true">
    <div class="modal-dialog modal-dialog-centered" role="document">
        <div class="modal-content">
            <div class="modal-header">
                <h5 class="modal-title"><i class="icon-base ri ri-arrow-up-down-line me-2"></i>Export / Import Project</h5>
                <button type="button" class="btn-close" data-bs-dismiss="modal" aria-label="Close"></button>
            </div>
            <div class="px-4 pt-3">
                <ul class="nav nav-tabs" role="tablist">
                    <li class="nav-item" role="presentation">
                        <button type="button" class="nav-link active" data-bs-toggle="tab" data-bs-target="#projectExportPane" role="tab">
                            <i class="icon-base ri ri-download-2-line me-1"></i>Export
                        </button>
                    </li>
                    <li class="nav-item" role="presentation">
                        <button type="button" class="nav-link" data-bs-toggle="tab" data-bs-target="#projectImportPane" role="tab">
                            <i class="icon-base ri ri-upload-2-line me-1"></i>Import
                        </button>
                    </li>
                    <li class="nav-item ms-auto d-flex align-items-center">
                        <a href="{{ route('projects.export-format') }}" class="btn btn-sm btn-text-primary" title="Download the description of each field of the JSON file (Markdown)">
                            <i class="icon-base ri ri-file-info-line me-1"></i>JSON fields
                        </a>
                    </li>
                </ul>
            </div>
            <div class="tab-content p-0">
                {{-- Export --}}
                <div class="tab-pane fade show active" id="projectExportPane" role="tabpanel">
                    <form id="projectExportForm" method="GET" action="{{ route('projects.export', $project) }}">
                        <div class="modal-body">
                            <p class="text-muted small mb-3">Choose what to save in the JSON file.</p>
                            <div class="form-check mb-2 pb-2 border-bottom">
                                <input class="form-check-input" type="checkbox" id="exportSelectAll" checked>
                                <label class="form-check-label fw-medium" for="exportSelectAll">Select all</label>
                            </div>
                            @foreach ($transferSections as $key => $label)
                                <div class="form-check mb-2">
                                    <input class="form-check-input export-section" type="checkbox" name="sections[]" value="{{ $key }}" id="export-{{ $key }}" checked>
                                    <label class="form-check-label" for="export-{{ $key }}">{{ $label }}</label>
                                </div>
                            @endforeach
                        </div>
                        <div class="modal-footer">
                            <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Close</button>
                            <button type="submit" class="btn btn-primary" id="projectExportBtn">
                                <i class="icon-base ri ri-download-2-line me-1"></i>Export JSON
                            </button>
                        </div>
                    </form>
                </div>

                {{-- Import --}}
                <div class="tab-pane fade" id="projectImportPane" role="tabpanel">
                    @if ($transferCanImport)
                        <form id="projectImportForm">
                            <div class="modal-body">
                                <label for="projectImportFile" class="form-label">Project export file (.json)</label>
                                <input type="file" class="form-control" id="projectImportFile" accept=".json,application/json">

                                <div id="projectImportSections" class="mt-3 d-none">
                                    <p class="text-muted small mb-2" id="projectImportSource"></p>
                                    <div class="form-check mb-2 pb-2 border-bottom">
                                        <input class="form-check-input" type="checkbox" id="importSelectAll" checked>
                                        <label class="form-check-label fw-medium" for="importSelectAll">Select all</label>
                                    </div>
                                    @foreach ($transferSections as $key => $label)
                                        <div class="form-check mb-2 import-section-row" data-section="{{ $key }}">
                                            <input class="form-check-input import-section" type="checkbox" value="{{ $key }}" id="import-{{ $key }}" checked>
                                            <label class="form-check-label" for="import-{{ $key }}">
                                                {{ $label }} <span class="text-muted small import-section-count"></span>
                                            </label>
                                        </div>
                                    @endforeach
                                    <div class="alert alert-warning small mt-3 mb-0">
                                        Protocol and Research Question Framework replace this project's current values.
                                        The other items are added to the existing ones; items with the same text are skipped.
                                        Quality Assessment turns that phase on (never off) and adds its questions with their scores.
                                    </div>
                                </div>

                                <div id="projectImportError" class="alert alert-danger mt-3 mb-0 d-none"></div>
                                <div id="projectImportResult" class="alert alert-success mt-3 mb-0 d-none"></div>
                            </div>
                            <div class="modal-footer">
                                <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Close</button>
                                <button type="submit" class="btn btn-primary" id="projectImportBtn" disabled>
                                    <i class="icon-base ri ri-upload-2-line me-1"></i>Import
                                </button>
                            </div>
                        </form>
                    @else
                        <div class="modal-body">
                            <p class="text-muted mb-0">Only the project owner can import data into this project.</p>
                        </div>
                        <div class="modal-footer">
                            <button type="button" class="btn btn-outline-secondary" data-bs-dismiss="modal">Close</button>
                        </div>
                    @endif
                </div>
            </div>
        </div>
    </div>
</div>

<script>
document.addEventListener('DOMContentLoaded', function () {
    const modal = document.getElementById('projectTransferModal');
    if (!modal) return;

    // Keeps a "Select all" box in step with its checkboxes; returns a refresh function
    const bindSelectAll = function (selectAll, getBoxes, onChange) {
        const refresh = function () {
            const boxes = getBoxes();
            const checked = boxes.filter(b => b.checked).length;
            selectAll.checked = boxes.length > 0 && checked === boxes.length;
            selectAll.indeterminate = checked > 0 && checked < boxes.length;
            onChange(checked);
        };
        selectAll.addEventListener('change', function () {
            getBoxes().forEach(b => { b.checked = selectAll.checked; });
            refresh();
        });
        getBoxes().forEach(b => b.addEventListener('change', refresh));
        return refresh;
    };

    // Export
    const exportForm = document.getElementById('projectExportForm');
    const exportBoxes = Array.from(exportForm.querySelectorAll('.export-section'));
    const exportBtn = document.getElementById('projectExportBtn');
    bindSelectAll(document.getElementById('exportSelectAll'), () => exportBoxes, checked => { exportBtn.disabled = checked === 0; });
    exportForm.addEventListener('submit', function (e) {
        if (!exportBoxes.some(b => b.checked)) e.preventDefault();
    });

    // Import
    const importForm = document.getElementById('projectImportForm');
    if (!importForm) return;
    const fileInput = document.getElementById('projectImportFile');
    const sectionsBox = document.getElementById('projectImportSections');
    const source = document.getElementById('projectImportSource');
    const rows = Array.from(importForm.querySelectorAll('.import-section-row'));
    const importBtn = document.getElementById('projectImportBtn');
    const errorBox = document.getElementById('projectImportError');
    const resultBox = document.getElementById('projectImportResult');
    let imported = false;

    const visibleBoxes = () => rows.filter(r => !r.classList.contains('d-none')).map(r => r.querySelector('.import-section'));
    const refreshImport = bindSelectAll(document.getElementById('importSelectAll'), visibleBoxes,
        checked => { importBtn.disabled = checked === 0; });

    const showError = function (message) {
        errorBox.textContent = message;
        errorBox.classList.remove('d-none');
    };
    const reset = function () {
        errorBox.classList.add('d-none');
        resultBox.classList.add('d-none');
        sectionsBox.classList.add('d-none');
        importBtn.disabled = true;
    };

    fileInput.addEventListener('change', function () {
        reset();
        const file = fileInput.files[0];
        if (!file) return;
        file.text().then(function (text) {
            let data;
            try {
                data = JSON.parse(text);
            } catch (e) {
                showError('The file is not valid JSON.');
                return;
            }
            if (!data || data.format !== 'ai-litreview-project') {
                showError('The file is not a project export of this application.');
                return;
            }
            let found = 0;
            rows.forEach(function (row) {
                const value = data[row.dataset.section];
                const present = value !== undefined && value !== null && typeof value === 'object';
                row.classList.toggle('d-none', !present);
                row.querySelector('.import-section').checked = present;
                row.querySelector('.import-section-count').textContent = Array.isArray(value)
                    ? '(' + value.length + ')' : '';
                if (present) found++;
            });
            if (found === 0) {
                showError('The file has nothing to import.');
                return;
            }
            const name = data.project && data.project.name ? data.project.name : 'a project';
            const date = data.exported_at ? new Date(data.exported_at).toLocaleString() : '';
            source.textContent = 'Exported from "' + name + '"' + (date ? ' on ' + date : '') + '. Choose what to import:';
            sectionsBox.classList.remove('d-none');
            refreshImport();
        });
    });

    importForm.addEventListener('submit', function (e) {
        e.preventDefault();
        const chosen = visibleBoxes().filter(b => b.checked).map(b => b.value);
        if (!fileInput.files[0] || chosen.length === 0) return;

        const formData = new FormData();
        formData.append('file', fileInput.files[0]);
        chosen.forEach(s => formData.append('sections[]', s));

        errorBox.classList.add('d-none');
        importBtn.disabled = true;
        importBtn.innerHTML = '<span class="spinner-border spinner-border-sm me-1"></span>Importing...';

        fetch(@json(route('projects.import', $project)), {
            method: 'POST',
            headers: {
                'X-CSRF-TOKEN': document.querySelector('meta[name="csrf-token"]').content,
                'Accept': 'application/json',
            },
            body: formData,
        })
            .then(r => r.json().then(body => ({ ok: r.ok, body })))
            .then(function ({ ok, body }) {
                if (!ok || !body.success) {
                    const errors = body.errors ? Object.values(body.errors).flat().join(' ') : '';
                    showError(errors || body.message || 'The import failed.');
                    importBtn.disabled = false;
                    return;
                }
                const lines = body.summary.map(function (item) {
                    if (typeof item.result === 'string') return item.label + ': updated';
                    return item.label + ': ' + item.result.imported + ' added'
                        + (item.result.skipped ? ', ' + item.result.skipped + ' skipped' : '');
                });
                resultBox.innerHTML = '';
                const title = document.createElement('div');
                title.className = 'fw-medium mb-1';
                title.textContent = 'Import finished. The page will reload when you close this window.';
                const list = document.createElement('ul');
                list.className = 'mb-0 ps-3';
                lines.forEach(function (line) {
                    const li = document.createElement('li');
                    li.textContent = line;
                    list.appendChild(li);
                });
                resultBox.append(title, list);
                resultBox.classList.remove('d-none');
                sectionsBox.classList.add('d-none');
                fileInput.value = '';
                imported = true;
            })
            .catch(function () {
                showError('The import failed. Please try again.');
                importBtn.disabled = false;
            })
            .finally(function () {
                importBtn.innerHTML = '<i class="icon-base ri ri-upload-2-line me-1"></i>Import';
            });
    });

    modal.addEventListener('hidden.bs.modal', function () {
        if (imported) window.location.reload();
    });
});
</script>

<?php

namespace Tests\Feature\Sync;

use App\Models\Project;
use App\Models\Study;
use App\Models\User;
use Illuminate\Support\Facades\Storage;

/**
 * Files by SHA-256 (README section 7): chunked resumable uploads, downloads with Range, and the
 * study's pdf_sha256 ↔ the web's pdf_path.
 */
class FilesTest extends SyncApiTestCase
{
    private User $ana;
    private Project $project;
    private string $pdf;
    private string $sha;

    protected function setUp(): void
    {
        parent::setUp();
        Storage::fake('local');
        config(['filesystems.default' => 'local']);
        $this->ana = $this->makeUser('Ana Souza');
        $this->project = $this->activate($this->makeProject($this->ana));
        $this->asDesktop($this->ana);
        $this->pdf = '%PDF-1.7 ' . str_repeat('content ', 200);
        $this->sha = hash('sha256', $this->pdf);
    }

    private function url(string $path): string
    {
        return $this->syncUrl("/projects/{$this->project->uuid}" . $path);
    }

    private function putChunk(string $uploadId, int $start, string $bytes, int $total)
    {
        $end = $start + strlen($bytes) - 1;

        return $this->call('PUT', $this->url("/uploads/$uploadId"), [], [], [],
            $this->transformHeadersToServerVars($this->syncHeaders() + ['Content-Range' => "bytes $start-$end/$total", 'Content-Type' => 'application/octet-stream']),
            $bytes);
    }

    private function upload(): void
    {
        $id = $this->postJson($this->url('/uploads'), ['sha256' => $this->sha, 'size' => strlen($this->pdf), 'contentType' => 'application/pdf'])->json('uploadId');
        $this->putChunk($id, 0, $this->pdf, strlen($this->pdf))->assertOk();
        $this->postJson($this->url("/uploads/$id/complete"))->assertOk();
    }

    public function test_a_chunked_upload_resumes_and_stores_the_file_by_hash(): void
    {
        config(['sync.limits.chunk_bytes' => 1000]);
        $size = strlen($this->pdf);

        $start = $this->postJson($this->url('/uploads'), ['sha256' => $this->sha, 'size' => $size, 'contentType' => 'application/pdf']);
        $start->assertStatus(201)->assertJsonPath('received', 0)->assertJsonPath('complete', false);
        $this->assertMatchesSchema($start, 'api.json#/$defs/upload');
        $id = $start->json('uploadId');

        $first = $this->putChunk($id, 0, substr($this->pdf, 0, 1000), $size);
        $first->assertOk()->assertJsonPath('received', 1000);
        $this->assertMatchesSchema($first, 'api.json#/$defs/upload');

        // Out of order: the error says where to continue from
        $offset = $this->putChunk($id, 0, substr($this->pdf, 0, 1000), $size);
        $this->assertProblem($offset, 409, 'uploadOffset');
        $offset->assertJsonPath('received', 1000);

        // Starting again resumes the same upload
        $this->postJson($this->url('/uploads'), ['sha256' => $this->sha, 'size' => $size, 'contentType' => 'application/pdf'])
            ->assertOk()->assertJsonPath('uploadId', $id)->assertJsonPath('received', 1000);
        $this->getJson($this->url("/uploads/$id"))->assertOk()->assertJsonPath('received', 1000);

        $this->putChunk($id, 1000, substr($this->pdf, 1000), $size)->assertOk()->assertJsonPath('received', $size);
        $done = $this->postJson($this->url("/uploads/$id/complete"));
        $done->assertOk()->assertJsonPath('complete', true);
        $this->assertMatchesSchema($done, 'api.json#/$defs/upload');

        Storage::disk('local')->assertExists("sync-files/{$this->project->id}/{$this->sha}.pdf");
        $again = $this->postJson($this->url('/uploads'), ['sha256' => $this->sha, 'size' => $size, 'contentType' => 'application/pdf']);
        $again->assertOk()->assertJsonPath('complete', true);
        $this->assertMatchesSchema($again, 'api.json#/$defs/upload');
    }

    public function test_a_wrong_hash_is_discarded_and_large_files_refused(): void
    {
        $wrong = str_repeat('0', 64);
        $id = $this->postJson($this->url('/uploads'), ['sha256' => $wrong, 'size' => strlen($this->pdf), 'contentType' => 'application/pdf'])->json('uploadId');
        $this->putChunk($id, 0, $this->pdf, strlen($this->pdf))->assertOk();

        $this->assertProblem($this->postJson($this->url("/uploads/$id/complete")), 422, 'hashMismatch');
        $this->assertProblem($this->getJson($this->url("/uploads/$id")), 404, 'notFound');

        $this->assertProblem($this->postJson($this->url('/uploads'), ['sha256' => $this->sha, 'size' => 60 * 1024 * 1024, 'contentType' => 'application/pdf']), 413, 'fileTooLarge');
    }

    public function test_an_expired_upload_is_gone(): void
    {
        $id = $this->postJson($this->url('/uploads'), ['sha256' => $this->sha, 'size' => strlen($this->pdf), 'contentType' => 'application/pdf'])->json('uploadId');
        $this->travel(25)->hours();

        $this->assertProblem($this->putChunk($id, 0, $this->pdf, strlen($this->pdf)), 410, 'uploadExpired');
    }

    public function test_downloads_support_head_and_range(): void
    {
        $this->upload();

        $head = $this->call('HEAD', $this->url("/files/{$this->sha}"), [], [], [], $this->transformHeadersToServerVars($this->syncHeaders()));
        $head->assertOk();
        $this->assertSame((string) strlen($this->pdf), $head->headers->get('Content-Length'));

        $full = $this->get($this->url("/files/{$this->sha}"));
        $full->assertOk();
        $this->assertSame($this->pdf, $full->streamedContent());

        $part = $this->get($this->url("/files/{$this->sha}"), ['Range' => 'bytes=100-']);
        $part->assertStatus(206);
        $this->assertSame(substr($this->pdf, 100), $part->streamedContent());
        $this->assertSame('bytes 100-' . (strlen($this->pdf) - 1) . '/' . strlen($this->pdf), $part->headers->get('Content-Range'));

        $missing = str_repeat('a', 64);
        $this->call('HEAD', $this->url("/files/$missing"), [], [], [], $this->transformHeadersToServerVars($this->syncHeaders()))->assertNotFound();
        $this->assertProblem($this->getJson($this->url("/files/$missing")), 404, 'notFound');
    }

    public function test_a_study_with_an_uploaded_hash_gets_its_own_copy_of_the_pdf(): void
    {
        $this->upload();
        $reviewer = $this->reviewerOf($this->project, $this->ana);
        $a = self::uuid();
        $b = self::uuid();

        $this->push($this->project, [
            $this->change('study', $a, 'insert', ['custom_id' => 'S1', 'name' => 'A', 'pdf_sha256' => $this->sha, 'pdf_size' => strlen($this->pdf)], $reviewer),
            $this->change('study', $b, 'insert', ['custom_id' => 'S2', 'name' => 'B', 'pdf_sha256' => $this->sha, 'pdf_size' => strlen($this->pdf)], $reviewer),
        ])->assertJsonPath('results.0.status', 'accepted')->assertJsonPath('results.1.status', 'accepted');

        $first = Study::where('uuid', $a)->first();
        $second = Study::where('uuid', $b)->first();
        $this->assertNotNull($first->pdf_path);
        $this->assertNotSame($first->pdf_path, $second->pdf_path);
        $this->assertSame($this->pdf, Storage::disk('local')->get($first->pdf_path));

        // The web deletes a study's PDF when it deletes the study: the other copy stays
        Storage::disk('local')->delete($first->pdf_path);
        $first->delete();
        $this->get($this->url("/files/{$this->sha}"))->assertOk();
        Storage::disk('local')->assertExists($second->pdf_path);
    }

    public function test_a_hash_still_uploading_is_missing_file_and_one_never_sent_is_kept_without_file(): void
    {
        $reviewer = $this->reviewerOf($this->project, $this->ana);
        $this->postJson($this->url('/uploads'), ['sha256' => $this->sha, 'size' => strlen($this->pdf), 'contentType' => 'application/pdf']);
        $never = hash('sha256', 'never sent');
        $kept = self::uuid();

        $this->push($this->project, [
            $this->change('study', self::uuid(), 'insert', ['custom_id' => 'S1', 'name' => 'A', 'pdf_sha256' => $this->sha], $reviewer),
            $this->change('study', $kept, 'insert', ['custom_id' => 'S2', 'name' => 'B', 'pdf_sha256' => $never], $reviewer),
        ])->assertJsonPath('results.0.status', 'invalid')->assertJsonPath('results.0.code', 'missingFile')
            ->assertJsonPath('results.1.status', 'accepted');

        $study = Study::where('uuid', $kept)->first();
        $this->assertSame($never, $study->pdf_sha256);
        $this->assertNull($study->pdf_path);
    }

    public function test_a_pdf_uploaded_on_the_web_is_served_by_its_hash(): void
    {
        Storage::disk('local')->put("studies/{$this->project->id}/web.pdf", $this->pdf);
        $study = $this->makeStudy($this->project, ['pdf_path' => "studies/{$this->project->id}/web.pdf"]);

        $changes = collect($this->pull($this->project)->json('changes'));
        $fields = $changes->firstWhere('uuid', $study->uuid)['fields'];
        $this->assertSame($this->sha, $fields['pdf_sha256']);
        $this->assertSame(strlen($this->pdf), $fields['pdf_size']);
        $this->assertSame($this->pdf, $this->get($this->url("/files/{$this->sha}"))->streamedContent());

        // A new PDF on the web gets its hash when served; the old hash no longer finds a file
        Storage::disk('local')->put("studies/{$this->project->id}/new.pdf", 'other');
        $study->update(['pdf_path' => "studies/{$this->project->id}/new.pdf"]);
        $this->get($this->url("/files/{$this->sha}"))->assertNotFound();
        $record = $this->getJson($this->url("/records/study/{$study->uuid}"));
        $this->assertSame(hash('sha256', 'other'), $record->json('fields.pdf_sha256'));
    }
}

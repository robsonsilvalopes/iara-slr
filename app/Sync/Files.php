<?php

namespace App\Sync;

use App\Models\Project;
use App\Sync\Http\Problem;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Str;

/**
 * The files of a synced project, by SHA-256 (README section 7).
 *
 * Uploaded files are kept once per project in project_files (sync-files/<project>/<sha256>.pdf on
 * the default disk). A study never points its pdf_path at that file: the web deletes a study's
 * pdf_path when the PDF is replaced or the study deleted, and two studies can share a hash. A
 * study that gets a pdf_sha256 from the desktop gets its own copy instead, at a path like the
 * ones the web gives to uploaded PDFs.
 *
 * Studies whose PDF came from the web get the hash of their pdf_path in pdf_sha256 when they are
 * served; pdf_hashed_path records which pdf_path the hash describes, so a PDF the web replaces
 * is hashed again. A pdf_sha256 without pdf_path is a PDF the server never received.
 */
class Files
{
    /** The stored file of a hash in a project: [disk path, size], or null. */
    public function locate(int $projectId, string $sha256): ?array
    {
        $file = DB::table('project_files')->where('project_id', $projectId)->where('sha256', $sha256)->first();
        if ($file && Storage::disk()->exists($file->path)) {
            return [$file->path, (int) $file->size];
        }

        $studies = DB::table('studies')->where('project_id', $projectId)->where('pdf_sha256', $sha256)
            ->whereNotNull('pdf_path')->whereColumn('pdf_hashed_path', 'pdf_path')->get(['pdf_path', 'pdf_size']);
        foreach ($studies as $study) {
            if (Storage::disk()->exists($study->pdf_path)) {
                return [$study->pdf_path, (int) ($study->pdf_size ?? Storage::disk()->size($study->pdf_path))];
            }
        }

        return null;
    }

    /** Whether a hash is still being uploaded to the project (an open upload). */
    public function uploading(int $projectId, string $sha256): bool
    {
        return DB::table('sync_uploads')->where('project_id', $projectId)->where('sha256', $sha256)
            ->where('expires_at', '>', Carbon::now())->exists();
    }

    /** A copy of a stored file for one study; its disk path, or null when the file is not here. */
    public function copyForStudy(int $projectId, string $sha256): ?string
    {
        $source = $this->locate($projectId, $sha256);
        if ($source === null) {
            return null;
        }

        $path = 'studies/' . $projectId . '/' . time() . '_' . uniqid() . '_' . $sha256 . '.pdf';
        $stream = Storage::disk()->readStream($source[0]);
        try {
            Storage::disk()->writeStream($path, $stream, ['visibility' => 'public']);
        } finally {
            if (is_resource($stream)) {
                fclose($stream);
            }
        }

        return $path;
    }

    /**
     * The hash and size of a study's web PDF, stored in pdf_sha256/pdf_size without a revision
     * (they describe the pdf_path the record already has). Updates $row in place.
     */
    public function ensureStudyHash(object $row): void
    {
        if (empty($row->pdf_path) || ($row->pdf_hashed_path ?? null) === $row->pdf_path) {
            return;
        }
        $hash = $this->hashOf($row->pdf_path);
        if ($hash === null) {
            return;
        }
        [$row->pdf_sha256, $row->pdf_size] = $hash;
        $row->pdf_hashed_path = $row->pdf_path;
        DB::table('studies')->where('id', $row->id)->where('pdf_path', $row->pdf_path)
            ->update(['pdf_sha256' => $row->pdf_sha256, 'pdf_size' => $row->pdf_size, 'pdf_hashed_path' => $row->pdf_path]);
    }

    /** @return array{0: string, 1: int}|null [sha256, size] of a file on the default disk */
    public function hashOf(string $path): ?array
    {
        try {
            if (!Storage::disk()->exists($path)) {
                return null;
            }
            $stream = Storage::disk()->readStream($path);
        } catch (\Throwable $e) {
            Log::warning('Sync: could not read a study PDF to hash it: ' . $e->getMessage(), ['path' => $path]);

            return null;
        }
        $context = hash_init('sha256');
        $size = 0;
        while (!feof($stream)) {
            $chunk = fread($stream, 1 << 20);
            if ($chunk === false) {
                break;
            }
            $size += strlen($chunk);
            hash_update($context, $chunk);
        }
        fclose($stream);

        return [hash_final($context), $size];
    }

    public function deleteQuietly(?string $path): void
    {
        if (!$path) {
            return;
        }
        try {
            Storage::disk()->delete($path);
        } catch (\Throwable $e) {
            Log::warning('Sync: could not delete a file: ' . $e->getMessage(), ['path' => $path]);
        }
    }

    // ------------------------------------------------------------------------------------------
    // Uploads

    /** POST /uploads: [upload state, HTTP status]. */
    public function start(Project $project, int $userId, string $sha256, int $size, string $contentType): array
    {
        if ($size > (int) config('sync.limits.max_file_bytes')) {
            throw new Problem(413, 'fileTooLarge', 'The file is larger than limits.maxFileBytes.');
        }

        $stored = $this->locate($project->id, $sha256);
        if ($stored !== null) {
            return [['sha256' => $sha256, 'size' => $stored[1], 'received' => $stored[1], 'complete' => true], 200];
        }

        $open = DB::table('sync_uploads')->where('project_id', $project->id)->where('sha256', $sha256)
            ->where('size', $size)->where('expires_at', '>', Carbon::now())->orderBy('id')->first();
        if ($open) {
            return [$this->state($open), 200];
        }

        $uuid = (string) Str::uuid7();
        DB::table('sync_uploads')->insert([
            'uuid' => $uuid,
            'project_id' => $project->id,
            'user_id' => $userId,
            'sha256' => $sha256,
            'size' => $size,
            'content_type' => $contentType,
            'received' => 0,
            'path' => 'sync-uploads/' . $uuid . '.part',
            'expires_at' => Carbon::now()->addHours((int) config('sync.upload_hours')),
            'created_at' => Carbon::now(),
            'updated_at' => Carbon::now(),
        ]);
        Storage::disk('local')->put('sync-uploads/' . $uuid . '.part', '');

        return [$this->state($this->upload($project, $uuid)), 201];
    }

    /** An upload of the project, 404 when unknown. */
    public function upload(Project $project, string $uuid): object
    {
        $upload = DB::table('sync_uploads')->where('project_id', $project->id)->where('uuid', $uuid)->first();
        if (!$upload) {
            throw new Problem(404, 'notFound', 'No such upload.');
        }

        return $upload;
    }

    /** An upload that is still open: 410 uploadExpired otherwise. */
    public function openUpload(Project $project, string $uuid): object
    {
        $upload = $this->upload($project, $uuid);
        if (Carbon::parse($upload->expires_at)->isPast()) {
            $this->discard($upload);
            throw new Problem(410, 'uploadExpired', 'The upload expired: start it again.');
        }

        return $upload;
    }

    /** PUT /uploads/{upload}: appends a chunk that starts at `received`. */
    public function putChunk(Project $project, string $uuid, ?string $contentRange, string $body): array
    {
        return DB::transaction(function () use ($project, $uuid, $contentRange, $body) {
            $upload = $this->openUpload($project, $uuid);
            $upload = DB::table('sync_uploads')->where('id', $upload->id)->lockForUpdate()->first();

            if (!preg_match('/^bytes (\d+)-(\d+)\/(\d+)$/', trim((string) $contentRange), $m)) {
                throw new Problem(422, 'invalidRequest', 'Content-Range must be "bytes <start>-<end>/<total>".');
            }
            [$start, $end, $total] = [(int) $m[1], (int) $m[2], (int) $m[3]];
            if ($total !== (int) $upload->size) {
                throw new Problem(422, 'invalidRequest', 'The total of Content-Range is not the size of the upload.');
            }
            if ($start !== (int) $upload->received) {
                throw new Problem(409, 'uploadOffset', "The chunk must start at byte {$upload->received}.", ['received' => (int) $upload->received]);
            }
            $length = $end - $start + 1;
            if ($end < $start || $end >= $total || strlen($body) !== $length) {
                throw new Problem(422, 'invalidRequest', 'The body does not match Content-Range.');
            }
            if ($length > (int) config('sync.limits.chunk_bytes')) {
                throw new Problem(413, 'fileTooLarge', 'The chunk is larger than chunkBytes.');
            }

            $handle = fopen(Storage::disk('local')->path($upload->path), 'ab');
            fwrite($handle, $body);
            fclose($handle);

            DB::table('sync_uploads')->where('id', $upload->id)->update(['received' => $end + 1, 'updated_at' => Carbon::now()]);

            return $this->state(DB::table('sync_uploads')->where('id', $upload->id)->first());
        });
    }

    /** POST /uploads/{upload}/complete: checks the hash and stores the file. */
    public function complete(Project $project, string $uuid): array
    {
        $upload = $this->openUpload($project, $uuid);
        if ((int) $upload->received !== (int) $upload->size) {
            throw new Problem(409, 'uploadOffset', "Only {$upload->received} of {$upload->size} bytes arrived.", ['received' => (int) $upload->received]);
        }

        $local = Storage::disk('local')->path($upload->path);
        if (hash_file('sha256', $local) !== $upload->sha256) {
            $this->discard($upload);
            throw new Problem(422, 'hashMismatch', 'The SHA-256 of the received bytes is not the declared one: upload again.');
        }

        $path = 'sync-files/' . $project->id . '/' . $upload->sha256 . '.pdf';
        if ($this->locate($project->id, $upload->sha256) === null) {
            $stream = fopen($local, 'rb');
            Storage::disk()->writeStream($path, $stream);
            if (is_resource($stream)) {
                fclose($stream);
            }
            DB::table('project_files')->upsert([[
                'project_id' => $project->id,
                'sha256' => $upload->sha256,
                'size' => $upload->size,
                'content_type' => $upload->content_type,
                'path' => $path,
                'created_at' => Carbon::now(),
                'updated_at' => Carbon::now(),
            ]], ['project_id', 'sha256'], ['size', 'content_type', 'path', 'updated_at']);
        }
        $this->discard($upload);

        return ['sha256' => $upload->sha256, 'size' => (int) $upload->size, 'received' => (int) $upload->size, 'complete' => true];
    }

    public function discard(object $upload): void
    {
        Storage::disk('local')->delete($upload->path);
        DB::table('sync_uploads')->where('id', $upload->id)->delete();
    }

    /** schemas/api.json → upload */
    public function state(object $upload): array
    {
        return [
            'uploadId' => $upload->uuid,
            'sha256' => $upload->sha256,
            'size' => (int) $upload->size,
            'received' => (int) $upload->received,
            'chunkBytes' => (int) config('sync.limits.chunk_bytes'),
            'complete' => false,
            'expiresAt' => Carbon::parse($upload->expires_at, 'UTC')->utc()->format('Y-m-d\TH:i:s\Z'),
        ];
    }
}

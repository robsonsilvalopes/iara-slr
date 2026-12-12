<?php

namespace App\Models;

use App\Sync\Syncable;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

/**
 * A person within a project (sync entity `reviewer`). A reviewer created on a desktop exists
 * before it knows its web account: user_id is filled when the account claims it.
 */
class ProjectReviewer extends Model
{
    use Syncable;

    protected $fillable = [
        'uuid',
        'project_id',
        'user_id',
        'name',
        'initials',
    ];

    public function project(): BelongsTo
    {
        return $this->belongsTo(Project::class);
    }

    public function user(): BelongsTo
    {
        return $this->belongsTo(User::class);
    }

    /** Initials from a name: "Ana Maria Souza" → "AMS". */
    public static function initialsFor(string $name): ?string
    {
        $initials = '';
        foreach (preg_split('/\s+/u', trim($name)) ?: [] as $word) {
            if ($word !== '') {
                $initials .= mb_strtoupper(mb_substr($word, 0, 1));
            }
        }

        return $initials !== '' ? mb_substr($initials, 0, 20) : null;
    }
}

<?php

namespace App\Models;

use App\Sync\Syncable;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

/** A score a quality question can get, with the description of when to apply it. */
class QualityQuestionOption extends Model
{
    use Syncable;
    protected $fillable = [
        'quality_question_id',
        'score',
        'description',
    ];

    protected $casts = [
        'score' => 'float',
    ];

    public function question(): BelongsTo
    {
        return $this->belongsTo(QualityQuestion::class, 'quality_question_id');
    }
}

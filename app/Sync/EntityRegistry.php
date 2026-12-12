<?php

namespace App\Sync;

use App\Models;
use InvalidArgumentException;

/**
 * The 27 synced entities, in the dependency order of sync-api/entities.json, with the web
 * names of section 9 of the contract.
 */
final class EntityRegistry
{
    /** @var array<string, Entity>|null */
    private static ?array $entities = null;

    /** @return array<string, Entity> by contract name, in dependency order */
    public static function all(): array
    {
        return self::$entities ??= self::build();
    }

    public static function get(string $name): Entity
    {
        return self::all()[$name] ?? throw new InvalidArgumentException("Unknown sync entity: $name");
    }

    public static function has(string $name): bool
    {
        return isset(self::all()[$name]);
    }

    public static function forTable(string $table): ?Entity
    {
        foreach (self::all() as $entity) {
            if ($entity->table === $table) {
                return $entity;
            }
        }

        return null;
    }

    /** @return array<string, Entity> */
    private static function build(): array
    {
        $run = [
            'model_id' => ['ai_model_id', 'model'],
            'model_name' => ['ai_model_id', 'model'],
            'template_uuid' => ['template_id', 'ref', 'template'],
        ];
        $aiIo = [
            'input_ai' => ['input_ai', 'text'],
            'output_ai' => ['output_ai', 'text'],
            'duration_ms' => ['total_duration', 'int'],
            'input_tokens' => ['input_tokens', 'int'],
            'output_tokens' => ['output_tokens', 'int'],
            'reasoning_tokens' => ['reasoning_tokens', 'int'],
            'total_tokens' => ['total_tokens', 'int'],
            'cost' => ['cost', 'float'],
        ];
        $viaStudy = ['study_id', 'studies'];

        $list = [
            new Entity('reviewer', 1, 'project_reviewers', 'self', [
                'name' => ['name', 'text'],
                'initials' => ['initials', 'text'],
                'user_uuid' => ['user_id', 'userUuid'],
            ], model: Models\ProjectReviewer::class),

            new Entity('project', 2, 'projects', 'owner', [
                'name' => ['name', 'text'],
                'description' => ['description', 'text'],
                'objective' => ['objetivo', 'text'],
                'research_time_interval' => ['research_time_interval', 'text'],
                'area' => ['area', 'text'],
                'type_of_publication' => ['type_of_publication', 'text'],
                'quality_assessment' => ['quality_assessment', 'bool'],
                'sample_calibration' => ['sample_calibration', 'bool'],
                'calibration_settings' => ['calibration_settings', 'json'],
                'question_framework' => ['question_framework', 'text'],
                'question_framework_elements' => ['question_framework_elements', 'json'],
                'search_date_limit' => ['search_date_limit', 'bool'],
                'search_date_from' => ['search_date_from', 'date'],
                'search_date_to' => ['search_date_to', 'date'],
                'prisma_flow' => ['prisma_flow', 'json'],
                'prisma_checklist' => ['prisma_checklist', 'json'],
            ], model: Models\Project::class),

            new Entity('research_question', 3, 'research_questions', 'owner', [
                'custom_id' => ['custom_id', 'text'],
                'research_question' => ['research_question', 'text'],
                'answer' => ['answer', 'text'],
            ], model: Models\ResearchQuestion::class, customIdModel: Models\ResearchQuestion::class),

            new Entity('inclusion_criterion', 4, 'inclusion_criterias', 'owner', [
                'custom_id' => ['custom_id', 'text'],
                'inclusion_criteria' => ['inclusion_criteria', 'text'],
            ], model: Models\InclusionCriteria::class, customIdModel: Models\InclusionCriteria::class),

            new Entity('exclusion_criterion', 5, 'exclusion_criterias', 'owner', [
                'custom_id' => ['custom_id', 'text'],
                'exclusion_criteria' => ['exclusion_criteria', 'text'],
            ], model: Models\ExclusionCriteria::class, customIdModel: Models\ExclusionCriteria::class),

            new Entity('search_string', 6, 'search_strings', 'owner', [
                'database' => ['database', 'text'],
                'api_source' => ['api_source', 'text'],
                'string' => ['string', 'text'],
            ], model: Models\SearchString::class),

            // Only the templates of a project sync; the global ones (project_id null) do not
            new Entity('template', 7, 'templates', 'owner', [
                'name' => ['name', 'text'],
                'type' => ['type', 'text'],
                'template' => ['template', 'text'],
            ], model: Models\Template::class),

            new Entity('quality_question', 8, 'quality_questions', 'owner', [
                'custom_id' => ['custom_id', 'text'],
                'dimension' => ['dimension', 'text'],
                'question' => ['question', 'text'],
            ], model: Models\QualityQuestion::class, customIdModel: Models\QualityQuestion::class),

            new Entity('quality_question_option', 9, 'quality_question_options', 'owner', [
                'question_uuid' => ['quality_question_id', 'ref', 'quality_question'],
                'score' => ['score', 'float'],
                'description' => ['description', 'text'],
            ], projectVia: ['quality_question_id', 'quality_questions'], model: Models\QualityQuestionOption::class),

            new Entity('extraction_field', 10, 'extraction_data', 'owner', [
                'custom_id' => ['custom_id', 'text'],
                'name' => ['name', 'text'],
                'value' => ['value', 'text'],
                'note' => ['note', 'text'],
            ], model: Models\ExtractionData::class, customIdModel: Models\ExtractionData::class),

            new Entity('study', 11, 'studies', 'owner', [
                'custom_id' => ['custom_id', 'text'],
                'name' => ['name', 'text'],
                'year' => ['year', 'int'],
                'authors' => ['authors', 'text'],
                'document_type' => ['document_type', 'text'],
                'journal_conference' => ['journal_conference', 'text'],
                'tags' => ['tags', 'text'],
                'notes' => ['notes', 'text'],
                'doi' => ['doi', 'text'],
                'keywords' => ['keywords', 'text'],
                'source' => ['source', 'text'],
                'search_string_uuid' => ['search_string_id', 'ref', 'search_string'],
                'abstract' => ['abstract', 'text'],
                'link' => ['link', 'text'],
                'registration_method' => ['registration_method', 'text'],
                'duplicates_status' => ['status_duplicados_exclusao', 'status'],
                'initial_status' => ['status_selecao_inicial', 'status'],
                'initial_origin' => ['origem_selecao_inicial', 'text'],
                'initial_comment' => ['comentario_selecao_inicial', 'text'],
                'final_status' => ['status_selecao_final', 'status'],
                'final_comment' => ['comentario_selecao_final', 'text'],
                'extraction_status' => ['status_extracao', 'status'],
                'pdf_sha256' => ['pdf_sha256', 'text'],
                'pdf_size' => ['pdf_size', 'int'],
            ], model: Models\Study::class, customIdModel: Models\Study::class),

            new Entity('study_inclusion_criterion', 12, 'study_inclusion_criteria', 'owner', [
                'study_uuid' => ['study_id', 'ref', 'study'],
                'criterion_uuid' => ['inclusion_criteria_id', 'ref', 'inclusion_criterion'],
                'type' => ['type', 'text'],
            ], projectVia: $viaStudy, uniqueKeys: [['study_id', 'inclusion_criteria_id', 'type']]),

            new Entity('study_exclusion_criterion', 13, 'study_exclusion_criteria', 'owner', [
                'study_uuid' => ['study_id', 'ref', 'study'],
                'criterion_uuid' => ['exclusion_criteria_id', 'ref', 'exclusion_criterion'],
                'type' => ['type', 'text'],
            ], projectVia: $viaStudy, uniqueKeys: [['study_id', 'exclusion_criteria_id', 'type']]),

            new Entity('initial_calibration', 14, 'initial_calibrations', 'owner', [
                'sample_fraction' => ['sample_fraction', 'float'],
                'seed' => ['seed', 'int'],
                'created_by' => ['created_by', 'reviewer'],
                'approved_screening_uuid' => ['approved_screening_id', 'ref', 'initial_screening'],
                'approved_by' => ['approved_by', 'reviewer'],
                'approved_at' => ['approved_at', 'timestamp'],
                'approval' => ['approval', 'json'],
                'consolidated_by' => ['consolidated_by', 'reviewer'],
                'consolidated_at' => ['consolidated_at', 'timestamp'],
                'consolidation' => ['consolidation', 'json'],
            ], uniqueKeys: [['project_id']], model: Models\InitialCalibration::class),

            new Entity('initial_calibration_study', 15, 'initial_calibration_study', 'owner', [
                'calibration_uuid' => ['initial_calibration_id', 'ref', 'initial_calibration'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'position' => ['position', 'int'],
            ], projectVia: $viaStudy, uniqueKeys: [['initial_calibration_id', 'study_id']]),

            new Entity('initial_screening', 16, 'initial_screenings', 'owner', [
                'name' => ['nome', 'text'],
                'kind' => ['tipo', 'kind'],
                ...$run,
                'temperature' => ['temperature', 'float'],
                'reasoning_effort' => ['reasoning_effort', 'text'],
                'scope' => ['scope', 'text'],
                'calibration_uuid' => ['initial_calibration_id', 'ref', 'initial_calibration'],
                'reviewer_uuid' => ['responsavel_id', 'reviewer'],
                'date' => ['data', 'date'],
                'executor' => ['executor', 'text'],
            ], model: Models\InitialScreening::class),

            new Entity('initial_screening_study', 17, 'initial_screening_study', 'run', [
                'screening_uuid' => ['initial_screening_id', 'ref', 'initial_screening'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'status' => ['status', 'status'],
                ...$aiIo,
            ], projectVia: $viaStudy, uniqueKeys: [['initial_screening_id', 'study_id']],
                run: ['run' => 'initial_screening', 'column' => 'initial_screening_id']),

            new Entity('screening_inclusion_criterion', 18, 'study_inclusion_criteria_screening', 'run', [
                'phase' => ['', 'phase'],
                'screening_uuid' => ['', 'phase'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'criterion_uuid' => ['inclusion_criteria_id', 'ref', 'inclusion_criterion'],
            ], projectVia: $viaStudy, uniqueKeys: [['study_id', 'inclusion_criteria_id', 'initial_screening_id', 'final_screening_id']],
                run: ['phase' => true]),

            new Entity('screening_exclusion_criterion', 19, 'study_exclusion_criteria_screening', 'run', [
                'phase' => ['', 'phase'],
                'screening_uuid' => ['', 'phase'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'criterion_uuid' => ['exclusion_criteria_id', 'ref', 'exclusion_criterion'],
            ], projectVia: $viaStudy, uniqueKeys: [['study_id', 'exclusion_criteria_id', 'initial_screening_id', 'final_screening_id']],
                run: ['phase' => true]),

            new Entity('final_screening', 20, 'final_screenings', 'owner', [
                'name' => ['nome', 'text'],
                'kind' => ['tipo', 'kind'],
                ...$run,
                'temperature' => ['temperature', 'float'],
                'reasoning_effort' => ['reasoning_effort', 'text'],
                'reviewer_uuid' => ['responsavel_id', 'reviewer'],
                'date' => ['data', 'date'],
                'executor' => ['executor', 'text'],
            ], model: Models\FinalScreening::class),

            new Entity('final_screening_study', 21, 'final_screening_study', 'run', [
                'screening_uuid' => ['final_screening_id', 'ref', 'final_screening'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'status' => ['status', 'status'],
                ...$aiIo,
            ], projectVia: $viaStudy, uniqueKeys: [['final_screening_id', 'study_id']],
                run: ['run' => 'final_screening', 'column' => 'final_screening_id']),

            new Entity('extraction', 22, 'extractions', 'owner', [
                'name' => ['nome', 'text'],
                'kind' => ['tipo', 'kind'],
                ...$run,
                'temperature' => ['temperature', 'float'],
                'reviewer_uuid' => ['responsavel_id', 'reviewer'],
                'date' => ['data', 'date'],
                'executor' => ['executor', 'text'],
            ], model: Models\Extraction::class),

            new Entity('extraction_study', 23, 'extraction_study', 'run', [
                'extraction_uuid' => ['extraction_id', 'ref', 'extraction'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'evidence' => ['evidence', 'evidence', 'extraction_field'],
                ...$aiIo,
            ], projectVia: $viaStudy, uniqueKeys: [['extraction_id', 'study_id']],
                run: ['run' => 'extraction', 'column' => 'extraction_id']),

            new Entity('extraction_value', 24, 'study_extraction_data', 'run', [
                'extraction_uuid' => ['extraction_id', 'ref', 'extraction'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'field_uuid' => ['extraction_data_id', 'ref', 'extraction_field'],
                'value' => ['value', 'text'],
            ], projectVia: $viaStudy, uniqueKeys: [['study_id', 'extraction_data_id', 'extraction_id']],
                model: Models\StudyExtractionData::class, run: ['run' => 'extraction', 'column' => 'extraction_id']),

            new Entity('quality_assessment', 25, 'quality_assessments', 'owner', [
                'name' => ['name', 'text'],
                'kind' => ['type', 'kind'],
                ...$run,
                'temperature' => ['temperature', 'float'],
                'reviewer_uuid' => ['responsible_id', 'reviewer'],
                'date' => ['date', 'date'],
                'executor' => ['executor', 'text'],
            ], model: Models\QualityAssessment::class),

            new Entity('quality_assessment_study', 26, 'quality_assessment_study', 'run', [
                'assessment_uuid' => ['quality_assessment_id', 'ref', 'quality_assessment'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'evidence' => ['evidence', 'evidence', 'quality_question'],
                ...$aiIo,
            ], projectVia: $viaStudy, uniqueKeys: [['quality_assessment_id', 'study_id']],
                run: ['run' => 'quality_assessment', 'column' => 'quality_assessment_id']),

            new Entity('quality_score', 27, 'study_quality_scores', 'run', [
                'assessment_uuid' => ['quality_assessment_id', 'ref', 'quality_assessment'],
                'study_uuid' => ['study_id', 'ref', 'study'],
                'question_uuid' => ['quality_question_id', 'ref', 'quality_question'],
                'score' => ['score', 'float'],
                'justification' => ['justification', 'text'],
            ], projectVia: $viaStudy, uniqueKeys: [['quality_assessment_id', 'study_id', 'quality_question_id']],
                run: ['run' => 'quality_assessment', 'column' => 'quality_assessment_id']),
        ];

        $byName = [];
        foreach ($list as $entity) {
            $byName[$entity->name] = $entity;
        }

        return $byName;
    }
}

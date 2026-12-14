<?php

namespace Tests\Unit\Sync;

use App\Sync\EntityRegistry;
use PHPUnit\Framework\TestCase;

/**
 * The web's entity map matches the contract: names, order, writer and fields of every entity.
 */
class EntityRegistryTest extends TestCase
{
    private const CONTRACT = __DIR__ . '/../../../../sync-api';

    private static function manifest(): array
    {
        return json_decode(file_get_contents(self::CONTRACT . '/entities.json'), true, 512, JSON_THROW_ON_ERROR);
    }

    public function test_entities_follow_the_manifest_order_and_writers(): void
    {
        $expected = [];
        foreach (self::manifest()['entities'] as $entity) {
            $expected[$entity['name']] = [$entity['order'], $entity['writer']];
        }

        $actual = [];
        foreach (EntityRegistry::all() as $name => $entity) {
            $actual[$name] = [$entity->order, $entity->writer];
        }

        $this->assertSame($expected, $actual);
    }

    public function test_every_contract_field_is_mapped_and_nothing_else(): void
    {
        foreach (self::manifest()['entities'] as $manifest) {
            $schema = json_decode(file_get_contents(self::CONTRACT . '/' . $manifest['schema']), true, 512, JSON_THROW_ON_ERROR);
            $fields = array_keys($schema['properties']);
            $mapped = array_keys(EntityRegistry::get($manifest['name'])->fields);
            sort($fields);
            sort($mapped);

            $this->assertSame($fields, $mapped, "fields of {$manifest['name']}");
        }
    }

    public function test_references_point_to_entities_and_uuid_fields(): void
    {
        foreach (EntityRegistry::all() as $entity) {
            foreach ($entity->references() as $field => $target) {
                $this->assertTrue(EntityRegistry::has($target), "{$entity->name}.$field → $target");
                $this->assertStringEndsWith('_uuid', $field);
            }
        }
    }

    public function test_the_contract_lists_the_web_table_of_each_entity(): void
    {
        foreach (self::manifest()['entities'] as $manifest) {
            if ($manifest['name'] === 'reviewer') {
                continue; // a new table in the web (project_reviewers)
            }
            $table = EntityRegistry::get($manifest['name'])->table;
            $this->assertStringStartsWith($table, $manifest['webTable'], $manifest['name']);
        }
    }
}

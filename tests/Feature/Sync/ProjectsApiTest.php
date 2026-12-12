<?php

namespace Tests\Feature\Sync;

use App\Models\Project;
use App\Models\ProjectReviewer;
use Illuminate\Support\Facades\DB;

/**
 * GET/POST /projects, members and /reviewers/claim (openapi.yaml, README sections 1, 2 and 6).
 */
class ProjectsApiTest extends SyncApiTestCase
{
    public function test_lists_the_projects_the_account_owns_or_collaborates_on(): void
    {
        $ana = $this->makeUser('Ana Souza');
        $bruno = $this->makeUser('Bruno Lima');
        $own = $this->makeProject($ana, ['name' => 'Own']);
        $shared = $this->makeProject($bruno, ['name' => 'Shared']);
        $this->addCollaborator($shared, $ana);
        $this->makeProject($bruno, ['name' => 'Other']);

        $response = $this->asDesktop($ana)->getJson($this->syncUrl('/projects'));

        $response->assertOk();
        $this->assertMatchesSchema($response, 'api.json#/$defs/projectList');
        $projects = collect($response->json('projects'))->keyBy('name');
        $this->assertSame(['Own', 'Shared'], $projects->keys()->sort()->values()->all());
        $this->assertSame('owner', $projects['Own']['role']);
        $this->assertSame('collaborator', $projects['Shared']['role']);
        $this->assertSame($bruno->uuid, $projects['Shared']['owner']['uuid']);
        $this->assertSame($own->uuid, $projects['Own']['uuid']);
        // Listing does not start the sync of a project
        $this->assertNull($this->projectRev($own));
    }

    public function test_requires_a_served_schema_version(): void
    {
        $ana = $this->makeUser();
        $response = $this->asDesktop($ana)->withHeader('ALR-Schema-Version', '99')->getJson($this->syncUrl('/projects'));

        $this->assertProblem($response, 409, 'incompatibleVersion');
        $this->assertSame([1], $response->json('schemaVersions'));
    }

    public function test_creates_a_project_with_the_local_uuid_and_reviewers(): void
    {
        $ana = $this->makeUser('Ana Souza');
        $uuid = self::uuid();
        $reviewer = self::uuid();

        $response = $this->asDesktop($ana)->postJson($this->syncUrl('/projects'), [
            'uuid' => $uuid,
            'fields' => [
                'name' => 'Local review',
                'objective' => 'Map the field',
                'quality_assessment' => true,
                'sample_calibration' => false,
                'question_framework_elements' => ['P' => 'Population'],
            ],
            'reviewers' => [$reviewer],
        ]);

        $response->assertStatus(201);
        $this->assertMatchesSchema($response, 'api.json#/$defs/createdProject');
        $this->assertSame('owner', $response->json('project.role'));

        $project = Project::where('uuid', $uuid)->firstOrFail();
        $this->assertSame($ana->id, (int) $project->user_id);
        $this->assertSame('Map the field', $project->objetivo);
        $this->assertTrue((bool) $project->quality_assessment);
        $this->assertSame(['P' => 'Population'], $project->question_framework_elements);
        $this->assertTrue(DB::table('project_collaborators')->where('project_id', $project->id)->where('user_id', $ana->id)->exists());
        $this->assertSame($ana->id, (int) ProjectReviewer::where('uuid', $reviewer)->value('user_id'));
        $this->assertSame(1, ProjectReviewer::where('project_id', $project->id)->count());
        $this->assertNotNull($this->syncRecord('project', $uuid));
        $this->assertSame('r' . $this->projectRev($project), $response->json('cursor'));

        // The desktop then pushes every local record as an insert, the project and its reviewer included
        $this->push($project, [
            $this->change('reviewer', $reviewer, 'insert', ['name' => 'Ana S.', 'initials' => 'AS'], $reviewer),
            $this->change('project', $uuid, 'insert', ['name' => 'Local review', 'quality_assessment' => true, 'sample_calibration' => true], $reviewer),
        ])->assertOk()
            ->assertJsonPath('results.0.status', 'accepted')
            ->assertJsonPath('results.1.status', 'accepted');
        $this->assertSame('Ana S.', ProjectReviewer::where('uuid', $reviewer)->value('name'));
        $this->assertTrue((bool) $project->fresh()->sample_calibration);
    }

    public function test_refuses_an_existing_project_uuid_and_an_invalid_body(): void
    {
        $ana = $this->makeUser();
        $project = $this->makeProject($ana);
        $this->asDesktop($ana);

        $this->assertProblem($this->postJson($this->syncUrl('/projects'), [
            'uuid' => $project->uuid,
            'fields' => ['name' => 'X', 'quality_assessment' => false, 'sample_calibration' => false],
            'reviewers' => [self::uuid()],
        ]), 409, 'projectExists');

        $this->assertProblem($this->postJson($this->syncUrl('/projects'), [
            'uuid' => self::uuid(),
            'fields' => ['name' => 'X'],
            'reviewers' => [],
        ]), 422, 'invalidRequest');
    }

    public function test_members_lists_owner_and_collaborators_with_their_reviewers(): void
    {
        $ana = $this->makeUser('Ana Souza');
        $bruno = $this->makeUser('Bruno Lima');
        $project = $this->makeProject($ana);
        $this->addCollaborator($project, $bruno);

        $response = $this->asDesktop($bruno)->getJson($this->syncUrl("/projects/{$project->uuid}/members"));

        $response->assertOk();
        $this->assertMatchesSchema($response, 'api.json#/$defs/memberList');
        $members = collect($response->json('members'))->keyBy('user.uuid');
        $this->assertSame('owner', $members[$ana->uuid]['role']);
        $this->assertSame('collaborator', $members[$bruno->uuid]['role']);
        $this->assertSame([$this->reviewerOf($project, $bruno)], $members[$bruno->uuid]['reviewers']);
    }

    public function test_a_project_of_others_is_forbidden_and_an_unknown_one_not_found(): void
    {
        $ana = $this->makeUser();
        $carla = $this->makeUser('Carla Dias');
        $project = $this->makeProject($ana);
        $this->asDesktop($carla);

        $this->assertProblem($this->getJson($this->syncUrl("/projects/{$project->uuid}/members")), 403, 'forbidden');
        $this->assertProblem($this->getJson($this->syncUrl('/projects/' . self::uuid() . '/changes')), 404, 'notFound');
    }

    public function test_claim_links_local_reviewers_to_the_account(): void
    {
        $ana = $this->makeUser('Ana Souza');
        $bruno = $this->makeUser('Bruno Lima');
        $project = $this->activate($this->makeProject($ana));
        $this->addCollaborator($project, $bruno);
        $local = self::uuid();

        // The owner's desktop created a reviewer for Bruno before knowing his account
        $this->asDesktop($ana);
        $this->push($project, [
            $this->change('reviewer', $local, 'insert', ['name' => 'Bruno', 'initials' => 'BL'], $this->reviewerOf($project, $ana)),
        ])->assertJsonPath('results.0.status', 'accepted');

        $response = $this->actAs($bruno)->postJson($this->syncUrl("/projects/{$project->uuid}/reviewers/claim"), ['reviewers' => [$local]]);

        $response->assertOk();
        $this->assertMatchesSchema($response, 'api.json#/$defs/claimedReviewers');
        $this->assertSame($bruno->uuid, $response->json('reviewers.0.fields.user_uuid'));
        $this->assertSame($bruno->id, (int) ProjectReviewer::where('uuid', $local)->value('user_id'));

        // Already linked to Bruno: Ana cannot claim it
        $this->assertProblem(
            $this->actAs($ana)->postJson($this->syncUrl("/projects/{$project->uuid}/reviewers/claim"), ['reviewers' => [$local]]),
            409, 'reviewerClaimed'
        );
    }
}

#!/usr/bin/env bash
#
# One-time Google Cloud setup for keyless GitHub Actions deploys via Workload
# Identity Federation (OIDC). Idempotent: safe to re-run (also updates an
# existing OIDC provider's attribute mapping and condition).
#
# Prerequisites:
#   - The Cloud Run service `zena-website` must already exist so `run.developer`
#     can be bound to that single service instead of the whole project.
#   - Create a `website` GitHub environment with a required reviewer and a
#     `main`-only branch policy before setting the secrets printed at the end.
#
# Usage:
#   export ZENA_GCP_PROJECT=<project-id>
#   ./packages/website/scripts/gcp-setup-github.sh
#
# Optional overrides:
#   ZENA_GCP_REGION=us-central1
#   ZENA_GCP_REPO=cloud-run-images
#   GITHUB_REPO=elematic/zena
#   GITHUB_REPO_ID=1104528580
#   GITHUB_ENV=website

set -euo pipefail

PROJECT="${ZENA_GCP_PROJECT:?set ZENA_GCP_PROJECT to the Cloud Run project id}"
REGION="${ZENA_GCP_REGION:-us-central1}"
REPO="${ZENA_GCP_REPO:-cloud-run-images}"
SERVICE="zena-website"
GITHUB_REPO="${GITHUB_REPO:-elematic/zena}"
GITHUB_REPO_ID="${GITHUB_REPO_ID:-1104528580}"
GITHUB_ENV="${GITHUB_ENV:-website}"

POOL_ID="github-actions"
PROVIDER_ID="github"
DEPLOYER_SA_NAME="github-website-deployer"
DEPLOYER_SA_EMAIL="${DEPLOYER_SA_NAME}@${PROJECT}.iam.gserviceaccount.com"
RUNTIME_SA_NAME="zena-website-runtime"
RUNTIME_SA_EMAIL="${RUNTIME_SA_NAME}@${PROJECT}.iam.gserviceaccount.com"

echo "project:        $PROJECT"
echo "region:         $REGION"
echo "repo:           $REPO"
echo "service:        $SERVICE"
echo "github repo:    $GITHUB_REPO (id: $GITHUB_REPO_ID)"
echo "github env:     $GITHUB_ENV"
echo

echo "==> Enabling required APIs"
gcloud services enable \
  run.googleapis.com \
  artifactregistry.googleapis.com \
  iam.googleapis.com \
  iamcredentials.googleapis.com \
  sts.googleapis.com \
  --project "$PROJECT"

echo "==> Ensuring Artifact Registry repository ($REPO)"
if gcloud artifacts repositories describe "$REPO" \
  --location "$REGION" --project "$PROJECT" > /dev/null 2>&1; then
  echo "    $REPO already exists"
else
  gcloud artifacts repositories create "$REPO" \
    --repository-format docker \
    --location "$REGION" \
    --project "$PROJECT" \
    --description 'Cloud Run images'
  echo "    created $REPO"
fi

echo "==> Ensuring zero-role runtime service account ($RUNTIME_SA_EMAIL)"
if gcloud iam service-accounts describe "$RUNTIME_SA_EMAIL" --project "$PROJECT" > /dev/null 2>&1; then
  echo "    $RUNTIME_SA_EMAIL already exists"
else
  gcloud iam service-accounts create "$RUNTIME_SA_NAME" \
    --project "$PROJECT" \
    --display-name "Zena Website Cloud Run Runtime"
  echo "    created $RUNTIME_SA_EMAIL"
fi

echo "==> Ensuring deployer service account ($DEPLOYER_SA_EMAIL)"
if gcloud iam service-accounts describe "$DEPLOYER_SA_EMAIL" --project "$PROJECT" > /dev/null 2>&1; then
  echo "    $DEPLOYER_SA_EMAIL already exists"
else
  gcloud iam service-accounts create "$DEPLOYER_SA_NAME" \
    --project "$PROJECT" \
    --display-name "GitHub Actions Website Deployer"
  echo "    created $DEPLOYER_SA_EMAIL"
fi

PROJECT_NUMBER="$(gcloud projects describe "$PROJECT" --format='value(projectNumber)')"

echo "==> Granting scoped roles to $DEPLOYER_SA_EMAIL"
# Push container images to this Artifact Registry repository only.
gcloud artifacts repositories add-iam-policy-binding "$REPO" \
  --location "$REGION" \
  --project "$PROJECT" \
  --member "serviceAccount:${DEPLOYER_SA_EMAIL}" \
  --role roles/artifactregistry.writer > /dev/null

# Deploy revisions and update traffic on the zena-website Cloud Run service only.
gcloud run services add-iam-policy-binding "$SERVICE" \
  --region "$REGION" \
  --project "$PROJECT" \
  --member "serviceAccount:${DEPLOYER_SA_EMAIL}" \
  --role roles/run.developer > /dev/null

# Allow deploying revisions that run as the dedicated zero-role runtime account only.
gcloud iam service-accounts add-iam-policy-binding "$RUNTIME_SA_EMAIL" \
  --project "$PROJECT" \
  --member "serviceAccount:${DEPLOYER_SA_EMAIL}" \
  --role roles/iam.serviceAccountUser > /dev/null

echo "==> Ensuring Workload Identity Pool ($POOL_ID)"
if gcloud iam workload-identity-pools describe "$POOL_ID" \
  --location global --project "$PROJECT" > /dev/null 2>&1; then
  echo "    $POOL_ID already exists"
else
  gcloud iam workload-identity-pools create "$POOL_ID" \
    --location global \
    --project "$PROJECT" \
    --display-name "GitHub Actions"
  echo "    created $POOL_ID"
fi

ATTRIBUTE_MAPPING="google.subject=assertion.sub,attribute.repository_id=assertion.repository_id,attribute.environment=assertion.environment"
ATTRIBUTE_CONDITION="assertion.repository_id == '${GITHUB_REPO_ID}'"

echo "==> Ensuring OIDC Provider ($PROVIDER_ID)"
if gcloud iam workload-identity-pools providers describe "$PROVIDER_ID" \
  --location global --workload-identity-pool "$POOL_ID" --project "$PROJECT" > /dev/null 2>&1; then
  gcloud iam workload-identity-pools providers update-oidc "$PROVIDER_ID" \
    --location global \
    --project "$PROJECT" \
    --workload-identity-pool "$POOL_ID" \
    --attribute-mapping "$ATTRIBUTE_MAPPING" \
    --attribute-condition "$ATTRIBUTE_CONDITION" > /dev/null
  echo "    updated $PROVIDER_ID"
else
  gcloud iam workload-identity-pools providers create-oidc "$PROVIDER_ID" \
    --location global \
    --project "$PROJECT" \
    --workload-identity-pool "$POOL_ID" \
    --display-name "GitHub OIDC" \
    --issuer-uri "https://token.actions.githubusercontent.com" \
    --attribute-mapping "$ATTRIBUTE_MAPPING" \
    --attribute-condition "$ATTRIBUTE_CONDITION"
  echo "    created $PROVIDER_ID"
fi

SUBJECT="repo:${GITHUB_REPO}:environment:${GITHUB_ENV}"
echo "==> Allowing subject ${SUBJECT} to impersonate $DEPLOYER_SA_EMAIL"
gcloud iam service-accounts add-iam-policy-binding "$DEPLOYER_SA_EMAIL" \
  --project "$PROJECT" \
  --role roles/iam.workloadIdentityUser \
  --member "principal://iam.googleapis.com/projects/${PROJECT_NUMBER}/locations/global/workloadIdentityPools/${POOL_ID}/subject/${SUBJECT}" > /dev/null

WIF_PROVIDER="projects/${PROJECT_NUMBER}/locations/global/workloadIdentityPools/${POOL_ID}/providers/${PROVIDER_ID}"

echo
echo "Setup complete. Ensure the '${GITHUB_ENV}' GitHub environment exists"
echo "(with a required reviewer and main-only branch policy), then set these"
echo "environment secrets so real deploy values stay masked in public logs:"
echo
echo "  gh secret set ZENA_GCP_PROJECT --env ${GITHUB_ENV} --body \"${PROJECT}\""
echo "  gh secret set ZENA_GCP_REGION --env ${GITHUB_ENV} --body \"${REGION}\""
echo "  gh secret set ZENA_GCP_REPO --env ${GITHUB_ENV} --body \"${REPO}\""
echo "  gh secret set GCP_WORKLOAD_IDENTITY_PROVIDER --env ${GITHUB_ENV} --body \"${WIF_PROVIDER}\""
echo "  gh secret set GCP_SERVICE_ACCOUNT --env ${GITHUB_ENV} --body \"${DEPLOYER_SA_EMAIL}\""
echo "  gh secret set GCP_RUNTIME_SERVICE_ACCOUNT --env ${GITHUB_ENV} --body \"${RUNTIME_SA_EMAIL}\""
echo
echo "Then trigger a deploy from GitHub Actions or run:"
echo "  gh workflow run deploy-website.yml -f mode=preview"

#!/usr/bin/env bash
#
# One-time Google Cloud setup for keyless GitHub Actions deploys via Workload
# Identity Federation (OIDC). Idempotent: safe to re-run.
#
# Usage:
#   export ZENA_GCP_PROJECT=<project-id>
#   ./packages/website/scripts/gcp-setup-github.sh
#
# Optional overrides:
#   ZENA_GCP_REGION=us-central1
#   ZENA_GCP_REPO=cloud-run-images
#   GITHUB_REPO=elematic/zena

set -euo pipefail

PROJECT="${ZENA_GCP_PROJECT:?set ZENA_GCP_PROJECT to the Cloud Run project id}"
REGION="${ZENA_GCP_REGION:-us-central1}"
REPO="${ZENA_GCP_REPO:-cloud-run-images}"
GITHUB_REPO="${GITHUB_REPO:-elematic/zena}"

POOL_ID="github-actions"
PROVIDER_ID="github"
SA_NAME="github-website-deployer"
SA_EMAIL="${SA_NAME}@${PROJECT}.iam.gserviceaccount.com"

echo "project:     $PROJECT"
echo "region:      $REGION"
echo "repo:        $REPO"
echo "github repo: $GITHUB_REPO"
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

echo "==> Ensuring deployer service account ($SA_EMAIL)"
if gcloud iam service-accounts describe "$SA_EMAIL" --project "$PROJECT" > /dev/null 2>&1; then
  echo "    $SA_EMAIL already exists"
else
  gcloud iam service-accounts create "$SA_NAME" \
    --project "$PROJECT" \
    --display-name "GitHub Actions Website Deployer"
  echo "    created $SA_EMAIL"
fi

PROJECT_NUMBER="$(gcloud projects describe "$PROJECT" --format='value(projectNumber)')"

echo "==> Granting least-privilege roles to $SA_EMAIL"
# Push container images to this Artifact Registry repository only.
gcloud artifacts repositories add-iam-policy-binding "$REPO" \
  --location "$REGION" \
  --project "$PROJECT" \
  --member "serviceAccount:${SA_EMAIL}" \
  --role roles/artifactregistry.writer > /dev/null

# Deploy Cloud Run revisions and update traffic.
gcloud projects add-iam-policy-binding "$PROJECT" \
  --member "serviceAccount:${SA_EMAIL}" \
  --role roles/run.developer \
  --condition=None > /dev/null

# Allow acting as the default Compute Engine service account used by Cloud Run.
RUNTIME_SA="${PROJECT_NUMBER}-compute@developer.gserviceaccount.com"
if gcloud iam service-accounts describe "$RUNTIME_SA" --project "$PROJECT" > /dev/null 2>&1; then
  gcloud iam service-accounts add-iam-policy-binding "$RUNTIME_SA" \
    --project "$PROJECT" \
    --member "serviceAccount:${SA_EMAIL}" \
    --role roles/iam.serviceAccountUser > /dev/null
fi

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

echo "==> Ensuring OIDC Provider ($PROVIDER_ID)"
if gcloud iam workload-identity-pools providers describe "$PROVIDER_ID" \
  --location global --workload-identity-pool "$POOL_ID" --project "$PROJECT" > /dev/null 2>&1; then
  echo "    $PROVIDER_ID already exists"
else
  gcloud iam workload-identity-pools providers create-oidc "$PROVIDER_ID" \
    --location global \
    --project "$PROJECT" \
    --workload-identity-pool "$POOL_ID" \
    --display-name "GitHub OIDC" \
    --issuer-uri "https://token.actions.githubusercontent.com" \
    --attribute-mapping "google.subject=assertion.sub,attribute.actor=assertion.actor,attribute.repository=assertion.repository,attribute.ref=assertion.ref" \
    --attribute-condition "assertion.repository == '${GITHUB_REPO}'"
  echo "    created $PROVIDER_ID"
fi

echo "==> Allowing $GITHUB_REPO to impersonate $SA_EMAIL"
gcloud iam service-accounts add-iam-policy-binding "$SA_EMAIL" \
  --project "$PROJECT" \
  --role roles/iam.workloadIdentityUser \
  --member "principalSet://iam.googleapis.com/projects/${PROJECT_NUMBER}/locations/global/workloadIdentityPools/${POOL_ID}/attribute.repository/${GITHUB_REPO}" > /dev/null

WIF_PROVIDER="projects/${PROJECT_NUMBER}/locations/global/workloadIdentityPools/${POOL_ID}/providers/${PROVIDER_ID}"

echo
echo "Setup complete. Set these GitHub Actions repository variables:"
echo
echo "  gh variable set ZENA_GCP_PROJECT --body \"${PROJECT}\""
echo "  gh variable set ZENA_GCP_REGION --body \"${REGION}\""
echo "  gh variable set ZENA_GCP_REPO --body \"${REPO}\""
echo "  gh variable set GCP_WORKLOAD_IDENTITY_PROVIDER --body \"${WIF_PROVIDER}\""
echo "  gh variable set GCP_SERVICE_ACCOUNT --body \"${SA_EMAIL}\""
echo
echo "Then trigger a deploy from GitHub Actions or run:"
echo "  gh workflow run deploy-website.yml -f mode=preview"

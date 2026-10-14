{{/*
Expand the name of the chart.
*/}}
{{- define "netstate.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/*
Create a default fully qualified app name.
*/}}
{{- define "netstate.fullname" -}}
{{- if .Values.fullnameOverride }}
{{- .Values.fullnameOverride | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- $name := default .Chart.Name .Values.nameOverride }}
{{- if contains $name .Release.Name }}
{{- .Release.Name | trunc 63 | trimSuffix "-" }}
{{- else }}
{{- printf "%s-%s" .Release.Name $name | trunc 63 | trimSuffix "-" }}
{{- end }}
{{- end }}
{{- end }}

{{/*
Chart name and version as used by the chart label.
*/}}
{{- define "netstate.chart" -}}
{{- printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{- end }}

{{/*
Common labels.
*/}}
{{- define "netstate.labels" -}}
helm.sh/chart: {{ include "netstate.chart" . }}
{{ include "netstate.selectorLabels" . }}
{{- if .Chart.AppVersion }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
{{- end }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{/*
Selector labels.
*/}}
{{- define "netstate.selectorLabels" -}}
app.kubernetes.io/name: {{ include "netstate.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{/*
Name of the Secret holding the NetBird token / Discord webhook.
*/}}
{{- define "netstate.secretName" -}}
{{- if .Values.existingSecret.name }}
{{- .Values.existingSecret.name }}
{{- else }}
{{- printf "%s-secret" (include "netstate.fullname" .) }}
{{- end }}
{{- end }}

{{/*
Name of the PVC holding the state ledger.
*/}}
{{- define "netstate.pvcName" -}}
{{- if .Values.persistence.existingClaim }}
{{- .Values.persistence.existingClaim }}
{{- else }}
{{- printf "%s-state" (include "netstate.fullname" .) }}
{{- end }}
{{- end }}

{{/*
Name of the ServiceAccount for the reconcile Job.
*/}}
{{- define "netstate.serviceAccountName" -}}
{{- if .Values.serviceAccount.name }}
{{- .Values.serviceAccount.name }}
{{- else }}
{{- printf "%s" (include "netstate.fullname" .) }}
{{- end }}
{{- end }}

{{/*
The tool configuration (netstate.config.json) rendered from values, as a JSON
document. `managementUrl` is omitted when empty so the CLI falls back to the
hosted NetBird API.
*/}}
{{- define "netstate.toolConfigJson" -}}
{{- $tool := dict
    "manualChanges" (dict "mode" (default "review" .Values.toolConfig.manualChanges.mode))
    "resources" (default (list "group" "policy") .Values.toolConfig.resources)
    "stateFile" (default "/state/state.json" .Values.toolConfig.stateFile)
-}}
{{- if .Values.toolConfig.netbird.managementUrl -}}
{{- $_ := set $tool "netbird" (dict "managementUrl" .Values.toolConfig.netbird.managementUrl) -}}
{{- end -}}
{{- toJson $tool -}}
{{- end -}}

{{- define "seek.name" -}}
{{- default .Chart.Name .Values.nameOverride | trunc 63 | trimSuffix "-" }}
{{- end }}

{{- define "seek.fullname" -}}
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

{{- define "seek.labels" -}}
helm.sh/chart: {{ printf "%s-%s" .Chart.Name .Chart.Version | replace "+" "_" | trunc 63 | trimSuffix "-" }}
{{ include "seek.selectorLabels" . }}
app.kubernetes.io/version: {{ .Chart.AppVersion | quote }}
app.kubernetes.io/managed-by: {{ .Release.Service }}
{{- end }}

{{- define "seek.selectorLabels" -}}
app.kubernetes.io/name: {{ include "seek.name" . }}
app.kubernetes.io/instance: {{ .Release.Name }}
{{- end }}

{{- define "seek.secretName" -}}
{{- default (include "seek.fullname" .) .Values.auth.existingSecret }}
{{- end }}

{{- define "seek.image" -}}
{{- printf "%s:%s" .Values.image.repository (default .Chart.AppVersion .Values.image.tag) }}
{{- end }}

{{- define "seek.sharePaths" -}}
{{- $paths := list }}
{{- range .Values.shares }}
{{- $paths = append $paths (printf "/shares/%s" .name) }}
{{- end }}
{{- join ":" $paths }}
{{- end }}

{{/* Where apps reach seekd: http.publicUrl, or the first ingress host. */}}
{{- define "seek.publicUrl" -}}
{{- if .Values.http.publicUrl -}}
{{- .Values.http.publicUrl -}}
{{- else if and .Values.ingress.enabled .Values.ingress.hosts -}}
{{- $host := (first .Values.ingress.hosts).host -}}
{{- if .Values.ingress.tls -}}https://{{ $host }}{{- else -}}http://{{ $host }}{{- end -}}
{{- end -}}
{{- end }}

{{- define "seek.cnpgCluster" -}}
{{- printf "%s-db" (include "seek.fullname" .) | trunc 50 | trimSuffix "-" }}
{{- end }}

{{/* The secret holding the database connection. */}}
{{- define "seek.databaseSecret" -}}
{{- if .Values.database.existingSecret -}}
{{- .Values.database.existingSecret -}}
{{- else if .Values.database.cnpg.enabled -}}
{{- include "seek.cnpgCluster" . }}-app
{{- else -}}
{{- fail "database.enabled needs database.existingSecret or database.cnpg.enabled" -}}
{{- end -}}
{{- end }}

{{- define "seek.appSecretName" -}}
{{- default (printf "%s-app-secret" (include "seek.fullname" .)) .Values.appSecret.existingSecret }}
{{- end }}

{{/* One PG* variable, from a key of the database secret or a plain value. */}}
{{- define "seek.databaseVar" -}}
- name: {{ .name }}
  {{- if .key }}
  valueFrom:
    secretKeyRef:
      name: {{ .secret }}
      key: {{ .key }}
  {{- else if .value }}
  value: {{ .value | quote }}
  {{- else if has .what (list "user" "password") }}
  {{- fail (printf "database.keys.%s is needed with database.keys.password" .what) }}
  {{- else }}
  {{- fail (printf "database.keys.%s or database.%s is needed with database.keys.password" .what .what) }}
  {{- end }}
{{- end }}

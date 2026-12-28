{{- define "ariadne.name" -}}
{{- printf "ariadne-%s" .Release.Name | trunc 63 | trimSuffix "-" -}}
{{- end -}}

{{- define "ariadne.selector" -}}
app.kubernetes.io/name: ariadne
app.kubernetes.io/instance: {{ .Release.Name | quote }}
{{- end -}}

{{- define "ariadne.security" -}}
allowPrivilegeEscalation: false
readOnlyRootFilesystem: true
capabilities:
  drop: ["ALL"]
{{- end -}}

{{- define "ariadne.secret" -}}
- name: {{ .key }}
  valueFrom:
    secretKeyRef:
      name: {{ required "existingSecret must name an existing Secret" .secret | quote }}
      key: {{ .key }}
{{- end -}}

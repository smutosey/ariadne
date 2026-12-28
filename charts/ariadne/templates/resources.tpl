{{- $name := include "ariadne.name" . -}}
{{- $secret := .Values.existingSecret -}}
apiVersion: v1
kind: Service
metadata:
  name: {{ $name }}
  labels:
    {{- include "ariadne.selector" . | nindent 4 }}
spec:
  clusterIP: None
  selector:
    {{- include "ariadne.selector" . | nindent 4 }}
  ports:
    - name: http
      port: 8787
      targetPort: http
{{- if .Values.networkPolicy.enabled }}
---
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: {{ $name }}
  labels:
    {{- include "ariadne.selector" . | nindent 4 }}
spec:
  podSelector:
    matchLabels:
      {{- include "ariadne.selector" . | nindent 6 }}
  policyTypes: [Ingress]
  ingress:
    - from:
        - podSelector:
            matchLabels:
              ariadne-client: "true"
      ports:
        - protocol: TCP
          port: 8787
{{- end }}
---
apiVersion: apps/v1
kind: StatefulSet
metadata:
  name: {{ $name }}
  labels:
    {{- include "ariadne.selector" . | nindent 4 }}
spec:
  serviceName: {{ $name }}
  replicas: 1
  selector:
    matchLabels:
      {{- include "ariadne.selector" . | nindent 6 }}
  template:
    metadata:
      labels:
        {{- include "ariadne.selector" . | nindent 8 }}
    spec:
      automountServiceAccountToken: false
      enableServiceLinks: false
      {{- with .Values.imagePullSecrets }}
      imagePullSecrets:
        {{- toYaml . | nindent 8 }}
      {{- end }}
      securityContext:
        runAsNonRoot: true
        runAsUser: 10001
        runAsGroup: 10001
        fsGroup: 10001
        seccompProfile:
          type: RuntimeDefault
      # The simulator accepts this exact callback hostname.
      hostAliases:
        - ip: "127.0.0.1"
          hostnames: ["workspace"]
      containers:
        - name: workspace
          image: {{ default (printf "ghcr.io/smutosey/ariadne:%s" .Chart.AppVersion) .Values.images.workspace | quote }}
          imagePullPolicy: {{ .Values.images.pullPolicy }}
          securityContext:
            {{- include "ariadne.security" . | nindent 12 }}
          resources:
            {{- toYaml .Values.resources.workspace | nindent 12 }}
          env:
            - name: ARIADNE_BIND
              value: "0.0.0.0:8787"
            - name: ARIADNE_JIRA_URL
              value: "http://127.0.0.1:8790"
            - name: ARIADNE_INTAKE_MODE
              value: hybrid
            - name: ARIADNE_IMPORT_WORKERS
              value: "2"
            {{- range $key := list "ARIADNE_ADMIN_PASSWORD" "ARIADNE_DATABASE_URL" "ARIADNE_JIRA_KEY" "ARIADNE_WEBHOOK_SECRET" }}
            {{- include "ariadne.secret" (dict "key" $key "secret" $secret) | nindent 12 }}
            {{- end }}
          ports:
            - name: http
              containerPort: 8787
          readinessProbe:
            httpGet:
              path: /health
              port: http
            timeoutSeconds: 4
            periodSeconds: 5
          livenessProbe:
            tcpSocket:
              port: http
            initialDelaySeconds: 60
            failureThreshold: 6
          volumeMounts:
            - name: models
              mountPath: /app/models
        - name: fixture
          image: {{ default (printf "ghcr.io/smutosey/ariadne-jira-fixture:%s" .Chart.AppVersion) .Values.images.fixture | quote }}
          imagePullPolicy: {{ .Values.images.pullPolicy }}
          securityContext:
            {{- include "ariadne.security" . | nindent 12 }}
          resources:
            {{- toYaml .Values.resources.fixture | nindent 12 }}
          env:
            - name: ARIADNE_MOCK_BIND
              value: "127.0.0.1"
            - name: ARIADNE_MOCK_STATE
              value: /state/fixture.json
            - name: ARIADNE_MOCK_WEBHOOK
              value: "http://workspace:8787/api/webhooks/jira"
            {{- include "ariadne.secret" (dict "key" "ARIADNE_WEBHOOK_SECRET" "secret" $secret) | nindent 12 }}
          readinessProbe:
            exec:
              command:
                - python
                - -B
                - -c
                - "from urllib.request import urlopen; urlopen('http://127.0.0.1:8790/rest/api/2/issue/STD-1', timeout=2).close()"
            timeoutSeconds: 3
            periodSeconds: 5
          volumeMounts:
            - name: simulator
              mountPath: /state
  volumeClaimTemplates:
    {{- range $volume := list "models" "simulator" }}
    - metadata:
        name: {{ $volume }}
      spec:
        accessModes: [ReadWriteOnce]
        {{- if ne $.Values.storage.className nil }}
        storageClassName: {{ $.Values.storage.className | quote }}
        {{- end }}
        resources:
          requests:
            storage: {{ index $.Values.storage $volume | quote }}
    {{- end }}

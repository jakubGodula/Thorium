# Thorium ML / ONNX ThreatScorer Sidecar

Lightweight, EU-sovereign local scoring sidecar implementing the `POST /score` HTTP contract expected by `thorium-control --ml-scorer-url`.

## Run

```bash
python3 ml-scorer/server.py --listen 127.0.0.1:8090
# Optional: load a trained ONNX binary classifier (requires `pip install onnxruntime numpy`)
python3 ml-scorer/server.py --listen 127.0.0.1:8090 --onnx-model model.onnx
```

Then start `thorium-control` with:

```bash
thorium-control --ml-scorer-url http://127.0.0.1:8090/score
```

## Test

```bash
python3 -m unittest discover -s ml-scorer -p "test_*.py" -v
```

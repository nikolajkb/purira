from fastapi import FastAPI, HTTPException
from fastapi.middleware.cors import CORSMiddleware
from models import (
    AddEpisodeRequest,
    SearchRequest,
    SearchResponse,
    HealthResponse
)
from graphiti_client import graphiti_manager
import logging

# Configure logging
logging.basicConfig(level=logging.INFO)
logger = logging.getLogger(__name__)

app = FastAPI(
    title="Purira Graphiti Memory Service",
    description="Knowledge graph memory service for Purira assistant",
    version="1.0.0"
)

# CORS configuration
app.add_middleware(
    CORSMiddleware,
    allow_origins=["*"],  # In production, specify exact origins
    allow_credentials=True,
    allow_methods=["*"],
    allow_headers=["*"],
)

@app.on_event("startup")
async def startup_event():
    """Initialize Graphiti on startup"""
    logger.info("Initializing Graphiti...")
    await graphiti_manager.initialize()
    logger.info("Graphiti ready")

@app.get("/health", response_model=HealthResponse)
async def health_check():
    """Health check endpoint"""
    neo4j_ok = await graphiti_manager.health_check()
    return HealthResponse(
        status="healthy" if neo4j_ok else "unhealthy",
        neo4j_connected=neo4j_ok
    )

@app.post("/add_episode")
async def add_episode(request: AddEpisodeRequest):
    """Add an episode to the knowledge graph"""
    try:
        result = await graphiti_manager.add_episode(
            name=request.name,
            content=request.content,
            source_description=request.source_description,
            reference_time=request.reference_time,
            group_id=request.group_id
        )
        return result
    except Exception as e:
        logger.error(f"Failed to add episode: {e}")
        raise HTTPException(status_code=500, detail=str(e))

@app.post("/search", response_model=SearchResponse)
async def search(request: SearchRequest):
    """Search the knowledge graph for relevant facts"""
    try:
        results = await graphiti_manager.search(
            query=request.query,
            num_results=request.num_results,
            group_id=request.group_id
        )
        return SearchResponse(
            facts=results["facts"]
        )
    except Exception as e:
        logger.error(f"Search failed: {e}")
        raise HTTPException(status_code=500, detail=str(e))

if __name__ == "__main__":
    import uvicorn
    uvicorn.run(app, host="0.0.0.0", port=8000)

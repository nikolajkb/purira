from pydantic import BaseModel, Field
from datetime import datetime
from typing import Optional, List

class AddEpisodeRequest(BaseModel):
    """Request to add an episode to the knowledge graph"""
    name: str = Field(..., description="Unique episode identifier")
    content: str = Field(..., description="Episode content (conversation, event, etc.)")
    source_description: str = Field(default="chat interaction", description="Description of source")
    reference_time: Optional[datetime] = Field(default=None, description="When event occurred")
    group_id: Optional[str] = Field(default=None, description="User/tenant isolation namespace")

class SearchRequest(BaseModel):
    """Request to search knowledge graph"""
    query: str = Field(..., description="Search query")
    num_results: int = Field(default=5, description="Number of results to return")
    group_id: Optional[str] = Field(default=None, description="Limit search to specific user/tenant")

class SearchResult(BaseModel):
    """Individual search result"""
    fact: str = Field(..., description="Extracted fact/relationship")
    entity_names: List[str] = Field(default_factory=list, description="Entities involved")
    created_at: datetime = Field(..., description="When fact was created")
    valid_at: Optional[datetime] = Field(None, description="When fact became valid")
    invalid_at: Optional[datetime] = Field(None, description="When fact was invalidated")

class SearchResponse(BaseModel):
    """Response containing search results"""
    facts: List[str] = Field(default_factory=list, description="List of relevant facts")

class HealthResponse(BaseModel):
    """Health check response"""
    status: str
    neo4j_connected: bool

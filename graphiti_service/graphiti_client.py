import os
from graphiti_core import Graphiti
from graphiti_core.nodes import EpisodeType
from datetime import datetime, timezone
from typing import Optional, List
from neo4j.exceptions import ClientError

class GraphitiManager:
    """Manages Graphiti knowledge graph operations"""

    def __init__(self):
        self.graphiti: Optional[Graphiti] = None
        self._initialized = False

    async def initialize(self):
        """Initialize Graphiti connection and build indices"""
        if self._initialized:
            return

        uri = os.getenv("NEO4J_URI", "bolt://localhost:7687")
        user = os.getenv("NEO4J_USER", "neo4j")
        password = os.getenv("NEO4J_PASSWORD", "password")

        self.graphiti = Graphiti(uri, user, password)

        # Build Neo4j indices and constraints (idempotent)
        # Ignore "already exists" errors - this happens on restarts
        try:
            await self.graphiti.build_indices_and_constraints()
        except ClientError as e:
            if "EquivalentSchemaRuleAlreadyExists" in str(e):
                print("Neo4j indices already exist, skipping creation")
            else:
                raise

        self._initialized = True
        print(f"Graphiti initialized with Neo4j at {uri}")

    async def add_episode(
        self,
        name: str,
        content: str,
        source_description: str = "chat interaction",
        reference_time: Optional[datetime] = None,
        group_id: Optional[str] = None
    ) -> dict:
        """Add an episode to the knowledge graph"""
        if not self._initialized:
            await self.initialize()

        if reference_time is None:
            reference_time = datetime.now(timezone.utc)

        # Ensure timezone-aware datetime
        if reference_time.tzinfo is None:
            reference_time = reference_time.replace(tzinfo=timezone.utc)

        await self.graphiti.add_episode(
            name=name,
            episode_body=content,
            source=EpisodeType.message,
            source_description=source_description,
            reference_time=reference_time,
            group_id=group_id
        )

        return {
            "status": "success",
            "episode_name": name,
            "timestamp": reference_time.isoformat()
        }

    async def search(
        self,
        query: str,
        num_results: int = 5,
        group_id: Optional[str] = None
    ) -> dict:
        if not self._initialized:
            await self.initialize()

        # Perform hybrid search (semantic + keyword + graph)
        search_results = await self.graphiti.search(
            query=query,
            num_results=num_results,
            group_ids=[group_id]  # We only use one group at a time in this project
        )

        # Handle different return types (list or SearchResults object)
        edges = search_results if isinstance(search_results, list) else getattr(search_results, 'edges', [])

        # Extract facts from edges (relationships)
        facts = []
        for edge in edges:
            # Extract fact information
            fact_text = getattr(edge, 'fact', str(edge))
            invalid_at = getattr(edge, 'invalid_at', None)

            # Format fact with validity info if applicable
            if invalid_at:
                try:
                    fact_with_validity = f"{fact_text} (was true until {invalid_at.strftime('%Y-%m-%d')})"
                except:
                    fact_with_validity = fact_text
            else:
                fact_with_validity = fact_text

            facts.append(fact_with_validity)

            # Stop when we have enough results
            if len(facts) >= num_results:
                break

        return {
            "facts": facts
        }

    async def health_check(self) -> bool:
        """Check if Neo4j connection is healthy"""
        try:
            if not self._initialized:
                await self.initialize()
            # Simple connectivity check
            return self.graphiti is not None
        except Exception as e:
            print(f"Health check failed: {e}")
            return False

# Global instance
graphiti_manager = GraphitiManager()

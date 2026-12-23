package dev.magnetite.bridge.plugin;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.logging.Level;
import java.util.logging.Logger;
import org.apache.maven.repository.internal.MavenRepositorySystemUtils;
import org.eclipse.aether.DefaultRepositorySystemSession;
import org.eclipse.aether.RepositorySystem;
import org.eclipse.aether.artifact.DefaultArtifact;
import org.eclipse.aether.collection.CollectRequest;
import org.eclipse.aether.connector.basic.BasicRepositoryConnectorFactory;
import org.eclipse.aether.graph.Dependency;
import org.eclipse.aether.impl.DefaultServiceLocator;
import org.eclipse.aether.repository.LocalRepository;
import org.eclipse.aether.repository.RemoteRepository;
import org.eclipse.aether.repository.RepositoryPolicy;
import org.eclipse.aether.resolution.ArtifactResult;
import org.eclipse.aether.resolution.DependencyRequest;
import org.eclipse.aether.spi.connector.RepositoryConnectorFactory;
import org.eclipse.aether.spi.connector.transport.TransporterFactory;
import org.eclipse.aether.transport.http.HttpTransporterFactory;

/** Resolves the libraries a plugin.yml lists from Maven Central. */
@SuppressWarnings("deprecation")
final class PluginLibraries {

    private PluginLibraries() {
    }

    static List<File> resolve(List<String> coordinates, File folder, Logger logger) {
        List<File> out = new ArrayList<>();
        if (coordinates.isEmpty()) {
            return out;
        }
        try {
            DefaultServiceLocator locator = MavenRepositorySystemUtils.newServiceLocator();
            locator.addService(RepositoryConnectorFactory.class, BasicRepositoryConnectorFactory.class);
            locator.addService(TransporterFactory.class, HttpTransporterFactory.class);
            RepositorySystem system = locator.getService(RepositorySystem.class);
            DefaultRepositorySystemSession session = MavenRepositorySystemUtils.newSession();
            // Some library files ask for the Java version.
            session.setSystemProperties(System.getProperties());
            session.setChecksumPolicy(RepositoryPolicy.CHECKSUM_POLICY_FAIL);
            session.setLocalRepositoryManager(system.newLocalRepositoryManager(session, new LocalRepository(folder)));
            CollectRequest request = new CollectRequest();
            request.setRepositories(List.of(new RemoteRepository.Builder("central", "default",
                    "https://repo.maven.apache.org/maven2/").build()));
            for (String coordinate : coordinates) {
                request.addDependency(new Dependency(new DefaultArtifact(coordinate.trim()), "runtime"));
            }
            for (ArtifactResult result : system.resolveDependencies(session, new DependencyRequest(request, null))
                    .getArtifactResults()) {
                out.add(result.getArtifact().getFile());
            }
        } catch (Exception e) {
            logger.log(Level.SEVERE, "Could not resolve the libraries " + coordinates, e);
        }
        return out;
    }
}

package dev.springvue.repository;

import dev.springvue.entity.Todo;
import org.springframework.data.jpa.repository.Modifying;
import org.springframework.data.jpa.repository.Query;
import org.springframework.data.repository.Repository;
import org.springframework.data.repository.query.Param;

import java.util.List;
import java.util.Optional;

/**
 * Deliberately not a JpaRepository: that would add findById and deleteById, which load a todo
 * without checking its owner. Every query here takes the user id.
 */
public interface TodoRepository extends Repository<Todo, Long> {

    List<Todo> findByUserIdOrderByCreatedAtDesc(Long userId);

    Optional<Todo> findByIdAndUserId(Long id, Long userId);

    long countByUserId(Long userId);

    Todo save(Todo todo);

    @Modifying
    @Query("delete from Todo t where t.id = :id and t.userId = :userId")
    int deleteByIdAndUserId(@Param("id") Long id, @Param("userId") Long userId);
}
